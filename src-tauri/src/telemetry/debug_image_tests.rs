use super::debug_image::{
    elf_debug_id, gnu_build_id, mach_o_debug_id, mach_o_uuid_and_size, DebugImage,
};

const BUILD_ID: [u8; 20] = [
    0x6c, 0x60, 0x88, 0x3c, 0x20, 0x28, 0x05, 0x9d, 0x23, 0x6c, 0xbe, 0xa1, 0x0b, 0x9b, 0x0c, 0xd7,
    0xaa, 0xbb, 0xcc, 0xdd,
];

fn note(kind: u32, name: &[u8], desc: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for field in [name.len() as u32, desc.len() as u32, kind] {
        out.extend(field.to_le_bytes());
    }
    for part in [name, desc] {
        out.extend(part);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

#[test]
fn ids_have_the_form_the_uploader_gives_the_same_file() {
    assert_eq!(
        elf_debug_id(&BUILD_ID),
        "3c88606c-2820-9d05-236c-bea10b9b0cd7"
    );
    assert_eq!(
        elf_debug_id(&BUILD_ID[..8]),
        "3c88606c-2820-9d05-0000-000000000000"
    );
    assert_eq!(
        mach_o_debug_id(BUILD_ID[..16].try_into().unwrap()),
        "6C60883C-2028-059D-236C-BEA10B9B0CD7"
    );
}

#[test]
fn the_build_id_is_found_behind_other_notes() {
    let mut notes = note(1, b"GNU\0", &[0; 16]);
    notes.extend(note(3, b"Go\0", b"other"));
    notes.extend(note(3, b"GNU\0", &BUILD_ID));

    assert_eq!(gnu_build_id(&notes), Some(&BUILD_ID[..]));
}

#[test]
fn notes_without_a_whole_build_id_give_none() {
    let whole = note(3, b"GNU\0", &BUILD_ID);

    assert_eq!(gnu_build_id(&[]), None);
    assert_eq!(gnu_build_id(&whole[..whole.len() - 1]), None);
    assert_eq!(gnu_build_id(&note(1, b"GNU\0", &BUILD_ID)), None);
    assert_eq!(gnu_build_id(&[0xff; 64]), None);
}

fn load_command(kind: u32, body: &[u8]) -> Vec<u8> {
    let mut out = kind.to_le_bytes().to_vec();
    out.extend((body.len() as u32 + 8).to_le_bytes());
    out.extend(body);
    out
}

fn segment(name: &[u8; 16], size: u64) -> Vec<u8> {
    let mut body = name.to_vec();
    body.extend(0x1_0000_0000u64.to_le_bytes());
    body.extend(size.to_le_bytes());
    body.extend([0; 32]);
    load_command(0x19, &body)
}

#[test]
fn a_mach_o_header_gives_its_uuid_and_text_size() {
    let mut header = vec![0; 32];
    header.extend(segment(b"__PAGEZERO\0\0\0\0\0\0", 0x1_0000_0000));
    header.extend(segment(b"__TEXT\0\0\0\0\0\0\0\0\0\0", 0x4000));
    let without_uuid = header.clone();
    header.extend(load_command(0x1b, &BUILD_ID[..16]));

    let uuid: [u8; 16] = BUILD_ID[..16].try_into().unwrap();
    assert_eq!(mach_o_uuid_and_size(&header), Some((uuid, 0x4000)));
    assert_eq!(mach_o_uuid_and_size(&without_uuid), None);
    assert_eq!(mach_o_uuid_and_size(&header[..header.len() - 1]), None);
    assert_eq!(mach_o_uuid_and_size(&[0; 64]), None);
}

#[test]
fn an_image_contains_its_first_byte_and_not_the_byte_after_its_last() {
    let image = DebugImage {
        debug_id: String::new(),
        load_address: 0x1000,
        size: 0x100,
    };
    let inside = [0xfff, 0x1000, 0x10ff, 0x1100].map(|address| image.contains(address));
    assert_eq!(inside, [false, true, true, false]);
}

/// The proof against the real file: the running test binary is named by the
/// build id `readelf` prints, and a captured address, moved to its offset in
/// the file as PostHog moves it, falls inside the function that `nm` lists.
#[cfg(target_os = "linux")]
mod own_binary {
    use std::process::Command;

    use super::super::crash::addressed;
    use super::super::debug_image::locate;
    use super::super::exception::ExceptionReport;

    fn run(tool: &str, args: &[&str]) -> String {
        let exe = std::env::current_exe().unwrap();
        let output = Command::new(tool).args(args).arg(exe).output().unwrap();
        assert!(output.status.success(), "{tool} failed");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    #[inline(never)]
    fn debug_image_crash_site() -> (String, u32) {
        let backtrace = std::backtrace::Backtrace::force_capture();
        (addressed(&backtrace), line!() - 1)
    }

    fn address(value: &serde_json::Value) -> u64 {
        let digits = value.as_str().unwrap().strip_prefix("0x").unwrap();
        u64::from_str_radix(digits, 16).unwrap()
    }

    #[test]
    fn is_named_by_its_build_id() {
        let notes = run("readelf", &["-n"]);
        let build_id = notes
            .lines()
            .find_map(|line| line.trim().strip_prefix("Build ID: "))
            .expect("the linker writes a build id");
        let debug_id = &locate().expect("an image").debug_id;

        let plain = debug_id.replace('-', "");
        assert_eq!(plain[16..], build_id[16..32]);
        let field = |bytes: [usize; 4]| bytes.map(|at| &build_id[at..at + 2]).concat();
        assert_eq!(plain[..8], field([6, 4, 2, 0]));
        assert_eq!(plain[8..16], field([10, 8, 14, 12]));
    }

    #[test]
    fn holds_a_captured_address_in_the_function_that_captured_it() {
        let (backtrace, line) = debug_image_crash_site();
        let report = ExceptionReport::panic("boom", "src/app.rs:1:1", &backtrace, locate());
        let list = report.exception_list();
        let frame = list[0]["stacktrace"]["frames"]
            .as_array()
            .unwrap()
            .iter()
            .find(|frame| {
                let function = frame["function"].as_str().unwrap();
                function.ends_with("debug_image_crash_site")
            })
            .expect("the crash site is in the backtrace");
        assert_eq!(frame["platform"], "native");
        assert_eq!(frame["lineno"], line);

        let images = report.debug_images().expect("an image");
        let offset = address(&frame["instruction_addr"]) - address(&images[0]["image_addr"]) - 1;
        let symbols = run("nm", &["-S", "--defined-only"]);
        let holder = symbols
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                let start = u64::from_str_radix(fields.next()?, 16).ok()?;
                let size = u64::from_str_radix(fields.next()?, 16).ok()?;
                let name = fields.nth(1)?;
                (start..start + size).contains(&offset).then_some(name)
            })
            .expect("a function at that offset");
        assert!(holder.contains("debug_image_crash_site"), "{holder}");
    }
}

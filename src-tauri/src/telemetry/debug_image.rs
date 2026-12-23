use std::sync::OnceLock;

/// The running program, named by the id its uploaded debug symbols carry.
/// With it, PostHog turns an instruction address into a function and line. It
/// holds no path, and no other library is ever listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebugImage {
    pub debug_id: String,
    pub load_address: u64,
    pub size: u64,
}

impl DebugImage {
    pub fn contains(&self, address: u64) -> bool {
        address
            .checked_sub(self.load_address)
            .is_some_and(|offset| offset < self.size)
    }
}

static OWN_IMAGE: OnceLock<Option<DebugImage>> = OnceLock::new();

/// Reads the program's headers once, before any panic: the lookup takes the
/// dynamic loader's lock, which a panicking thread may hold.
pub fn locate() -> Option<&'static DebugImage> {
    OWN_IMAGE.get_or_init(own_image).as_ref()
}

/// Safe in the panic hook: `None` until [`locate`] has run, and never a wait.
pub fn located() -> Option<&'static DebugImage> {
    OWN_IMAGE.get()?.as_ref()
}

#[cfg(all(
    target_os = "linux",
    target_pointer_width = "64",
    target_endian = "little"
))]
fn own_image() -> Option<DebugImage> {
    unsafe extern "C" fn read_first(
        info: *mut libc::dl_phdr_info,
        _size: libc::size_t,
        image: *mut libc::c_void,
    ) -> libc::c_int {
        *image.cast::<Option<DebugImage>>() = elf_image(&*info);
        1
    }
    let mut image: Option<DebugImage> = None;
    // SAFETY: `read_first` gets the pointer to `image` back and is done with it
    // when the call returns. The program itself is always the first entry, and
    // a non-zero return ends the walk there.
    unsafe { libc::dl_iterate_phdr(Some(read_first), (&raw mut image).cast()) };
    image
}

/// # Safety
/// `info` must describe an object that the dynamic loader has mapped.
#[cfg(all(
    target_os = "linux",
    target_pointer_width = "64",
    target_endian = "little"
))]
unsafe fn elf_image(info: &libc::dl_phdr_info) -> Option<DebugImage> {
    if info.dlpi_phdr.is_null() {
        return None;
    }
    let headers = std::slice::from_raw_parts(info.dlpi_phdr, usize::from(info.dlpi_phnum));
    let mapped = || headers.iter().filter(|h| h.p_type == libc::PT_LOAD);
    let start = mapped().map(|h| h.p_vaddr).min()?;
    let end = mapped().map(|h| h.p_vaddr + h.p_memsz).max()?;
    let build_id = headers
        .iter()
        .filter(|note| note.p_type == libc::PT_NOTE)
        .filter(|note| {
            mapped().any(|h| {
                h.p_vaddr <= note.p_vaddr && note.p_vaddr + note.p_memsz <= h.p_vaddr + h.p_memsz
            })
        })
        .find_map(|note| {
            let notes = (info.dlpi_addr + note.p_vaddr) as *const u8;
            gnu_build_id(std::slice::from_raw_parts(notes, note.p_memsz as usize))
        })?;
    Some(DebugImage {
        debug_id: elf_debug_id(build_id),
        load_address: info.dlpi_addr + start,
        size: end - start,
    })
}

#[cfg(target_os = "macos")]
#[allow(deprecated)] // libc defers these to the mach2 crate; two calls do not need it.
fn own_image() -> Option<DebugImage> {
    const MH_EXECUTE: u32 = 2;
    // SAFETY: dyld keeps the program mapped for the life of the process, and
    // its load commands follow its header.
    let (header, load_address) = unsafe {
        let header = (0..libc::_dyld_image_count())
            .map(|index| libc::_dyld_get_image_header(index))
            .find(|header| !header.is_null() && (**header).filetype == MH_EXECUTE)?;
        let len = MACH_HEADER_LEN + (*header).sizeofcmds as usize;
        (
            std::slice::from_raw_parts(header.cast::<u8>(), len),
            header as u64,
        )
    };
    let (uuid, size) = mach_o_uuid_and_size(header)?;
    Some(DebugImage {
        debug_id: mach_o_debug_id(uuid),
        load_address,
        size,
    })
}

/// PostHog's uploader cannot read Windows PDB files, so there is nothing to
/// look an address up in.
#[cfg(not(any(
    target_os = "macos",
    all(
        target_os = "linux",
        target_pointer_width = "64",
        target_endian = "little"
    )
)))]
fn own_image() -> Option<DebugImage> {
    None
}

/// The uploader's id for an ELF file: the first 16 build-id bytes as a GUID,
/// whose first three fields are little-endian. PostHog compares ids by case.
#[cfg(any(target_os = "linux", test))]
pub(super) fn elf_debug_id(build_id: &[u8]) -> String {
    let mut guid = [0; 16];
    for (to, from) in guid.iter_mut().zip(build_id) {
        *to = *from;
    }
    uuid::Uuid::from_bytes_le(guid).to_string()
}

/// The uploader's id for a Mach-O file: its `LC_UUID` in upper case.
#[cfg(any(target_os = "macos", test))]
pub(super) fn mach_o_debug_id(uuid: [u8; 16]) -> String {
    uuid::Uuid::from_bytes(uuid).to_string().to_uppercase()
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// Finds the build id in the bytes of one `PT_NOTE` segment.
#[cfg(any(target_os = "linux", test))]
pub(super) fn gnu_build_id(mut notes: &[u8]) -> Option<&[u8]> {
    const NT_GNU_BUILD_ID: u32 = 3;
    const HEADER_LEN: usize = 12;
    loop {
        let name_len = word(notes, 0)? as usize;
        let id_len = word(notes, 4)? as usize;
        let kind = word(notes, 8)?;
        let name = notes.get(HEADER_LEN..HEADER_LEN + name_len)?;
        let id_at = HEADER_LEN + name_len.next_multiple_of(4);
        let id = notes.get(id_at..id_at + id_len)?;
        if kind == NT_GNU_BUILD_ID && name == b"GNU\0" && !id.is_empty() {
            return Some(id);
        }
        notes = notes.get(id_at + id_len.next_multiple_of(4)..)?;
    }
}

#[cfg(any(target_os = "macos", test))]
pub(super) const MACH_HEADER_LEN: usize = 32;

/// Reads the `LC_UUID` and the `__TEXT` size from a 64-bit Mach-O header and
/// the load commands behind it.
#[cfg(any(target_os = "macos", test))]
pub(super) fn mach_o_uuid_and_size(header: &[u8]) -> Option<([u8; 16], u64)> {
    const LC_SEGMENT_64: u32 = 0x19;
    const LC_UUID: u32 = 0x1b;
    let mut commands = header.get(MACH_HEADER_LEN..)?;
    let (mut uuid, mut text_size) = (None, None);
    while uuid.is_none() || text_size.is_none() {
        let kind = word(commands, 0)?;
        let len = word(commands, 4)? as usize;
        let command = commands.get(..len.max(8))?;
        match kind {
            LC_UUID => uuid = Some(command.get(8..24)?.try_into().ok()?),
            LC_SEGMENT_64 if command.get(8..24)? == b"__TEXT\0\0\0\0\0\0\0\0\0\0" => {
                text_size = Some(u64::from_le_bytes(command.get(32..40)?.try_into().ok()?));
            }
            _ => {}
        }
        commands = &commands[command.len()..];
    }
    uuid.zip(text_size)
}

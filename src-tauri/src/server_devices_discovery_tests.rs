use super::*;

#[test]
fn control_discovery_is_the_only_running_server_port_source() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(control_ports(dir.path()).unwrap(), Vec::<u16>::new());
}


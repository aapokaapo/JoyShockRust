use std::{
    env, io,
    os::{
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixDatagram},
    },
    path::Path,
};

pub fn notify_ready() -> io::Result<()> {
    let Some(socket) = env::var_os("NOTIFY_SOCKET").filter(|path| !path.is_empty()) else {
        return Ok(());
    };
    let address = match socket.as_encoded_bytes().strip_prefix(b"@") {
        Some(name) => SocketAddr::from_abstract_name(name)?,
        None => SocketAddr::from_pathname(Path::new(&socket))?,
    };
    let sender = UnixDatagram::unbound()?;
    sender.set_nonblocking(true)?;
    sender.send_to_addr(b"READY=1", &address).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!("could not notify systemd of readiness: {err}"),
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use joyshockrust_config::paths::{APP_DIRECTORY, PROFILE_FILE};
    use joyshockrust_ipc::{RELOAD_SOCKET, STATUS_SOCKET};

    const UNIT: &str = include_str!("../../../dist/systemd/joyshockrust.service");

    #[test]
    fn user_unit_uses_the_paths_the_clients_look_for() {
        for expected in [
            format!("--profile-if-present %E/{APP_DIRECTORY}/{PROFILE_FILE} "),
            format!("--status-socket %t/{APP_DIRECTORY}/{STATUS_SOCKET} "),
            format!("--reload-socket %t/{APP_DIRECTORY}/{RELOAD_SOCKET}\n"),
            format!("--reload-profile %t/{APP_DIRECTORY}/{RELOAD_SOCKET}\n"),
            format!("RuntimeDirectory={APP_DIRECTORY}\n"),
        ] {
            assert!(
                UNIT.contains(&expected),
                "{expected:?} missing from the unit"
            );
        }
    }
}

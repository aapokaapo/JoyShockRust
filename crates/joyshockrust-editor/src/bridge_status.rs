//! One-shot queries of the bridge's status socket.

use adw::{gio, glib, prelude::*};
use joyshockrust_ipc::status::Field;

pub fn status_address() -> Option<gio::UnixSocketAddress> {
    joyshockrust_config::paths::runtime_socket(joyshockrust_ipc::STATUS_SOCKET)
        .map(|path| gio::UnixSocketAddress::new(&path))
}

pub(crate) async fn status_values<const N: usize>(
    client: &gio::SocketClient,
    address: &gio::UnixSocketAddress,
    keys: [Field; N],
) -> Result<[Option<String>; N], glib::Error> {
    let connection = client.connect_future(address).await?;
    let stream = gio::DataInputStream::new(&connection.input_stream());
    let mut values = std::array::from_fn(|_| None);
    for _ in 0..64 {
        let Some(line) = stream
            .read_line_utf8_future(glib::Priority::DEFAULT)
            .await?
        else {
            break;
        };
        for (slot, field) in values.iter_mut().zip(keys) {
            if slot.is_none()
                && let Some(value) = field.line_value(&line)
            {
                *slot = Some(value.to_owned());
            }
        }
        if values.iter().all(Option::is_some) {
            break;
        }
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use std::{io::Write, os::unix::net::UnixListener};

    use super::*;

    #[test]
    fn status_reads_related_gyro_fields_from_one_reply() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("status.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .write_all(b"version=1\nimu=1,2,3,0,0,1\nimu=ignored\ngyro_speed_dps=2.2\n")
                    .unwrap();
            });
            glib::MainContext::new().block_on(async {
                let client = gio::SocketClient::new();
                client.set_timeout(1);
                let address = gio::UnixSocketAddress::new(&path);
                let [imu, speed, absent] = status_values(
                    &client,
                    &address,
                    [Field::Imu, Field::GyroSpeedDps, Field::TouchContacts],
                )
                .await
                .unwrap();
                assert_eq!(imu.as_deref(), Some("1,2,3,0,0,1"));
                assert_eq!(speed.as_deref(), Some("2.2"));
                assert_eq!(absent, None);
            });
        });
    }
}

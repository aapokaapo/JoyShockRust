use std::fmt;

use joyshockrust_input::Transport;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Selection {
    #[default]
    Usb,
    Bluetooth,
    Auto,
}

impl Selection {
    pub const ALL: [Self; 3] = [Self::Usb, Self::Bluetooth, Self::Auto];

    pub fn parse(value: &str) -> Result<Self, &'static str> {
        Self::ALL
            .into_iter()
            .find(|selection| selection.as_str() == value)
            .ok_or("expected usb, bluetooth or auto")
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Usb => "usb",
            Self::Bluetooth => "bluetooth",
            Self::Auto => "auto",
        }
    }

    pub fn accepts(self, transport: Transport) -> bool {
        matches!(
            (self, transport),
            (Self::Usb | Self::Auto, Transport::Usb)
                | (Self::Bluetooth | Self::Auto, Transport::Bluetooth)
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelSelection {
    #[default]
    Any,
    #[serde(rename = "dualsense")]
    DualSense,
    #[serde(rename = "dualsense-edge")]
    DualSenseEdge,
}

impl ModelSelection {
    pub const ALL: [Self; 3] = [Self::Any, Self::DualSense, Self::DualSenseEdge];

    pub fn parse(value: &str) -> Result<Self, &'static str> {
        Self::ALL
            .into_iter()
            .find(|model| model.as_str() == value)
            .ok_or("expected any, dualsense or dualsense-edge")
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::DualSense => "dualsense",
            Self::DualSenseEdge => "dualsense-edge",
        }
    }
}

/// Controller address exposed by the Linux DualSense driver as HID unique ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControllerId([u8; 6]);

impl ControllerId {
    pub const fn from_bytes(bytes: [u8; 6]) -> Self {
        Self(bytes)
    }

    pub const fn bytes(self) -> [u8; 6] {
        self.0
    }

    pub fn parse(value: &str) -> Option<Self> {
        let mut address = [0; 6];
        let mut parts = value.split(':');
        for byte in &mut address {
            let part = parts.next()?;
            if part.len() != 2 || !part.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            *byte = u8::from_str_radix(part, 16).ok()?;
        }
        parts.next().is_none().then_some(Self(address))
    }
}

impl<'de> serde::Deserialize<'de> for ControllerId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&value).ok_or_else(|| {
            serde::de::Error::custom("expected a controller ID like 00:11:22:33:44:55")
        })
    }
}

impl serde::Serialize for ControllerId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl fmt::Display for ControllerId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, f] = self.0;
        write!(formatter, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}")
    }
}

#[cfg(all(test, feature = "profile"))]
mod serde_name_tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Wrapper<T> {
        value: T,
    }

    fn deserialize<T: serde::de::DeserializeOwned>(name: &str) -> T {
        toml::from_str::<Wrapper<T>>(&format!("value = \"{name}\""))
            .unwrap()
            .value
    }

    #[test]
    fn parse_and_serde_share_the_same_names() {
        for selection in Selection::ALL {
            assert_eq!(deserialize::<Selection>(selection.as_str()), selection);
            assert_eq!(Selection::parse(selection.as_str()), Ok(selection));
        }
        for model in ModelSelection::ALL {
            assert_eq!(deserialize::<ModelSelection>(model.as_str()), model);
            assert_eq!(ModelSelection::parse(model.as_str()), Ok(model));
        }
    }
}

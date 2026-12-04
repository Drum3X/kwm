//! Which XKB keyboard layout to use. The config wins; without a layout there, the
//! XKB_DEFAULT_* variables of the session are used (xkbcommon reads them itself), and without
//! those the system keyboard setting from systemd-localed (`localectl status`), which is what
//! a TTY login has.

use std::sync::OnceLock;

use smithay::input::keyboard::XkbConfig;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Xkb {
    pub model: String,
    pub layout: String,
    pub variant: String,
    pub options: Option<String>,
}

impl Xkb {
    pub fn for_config(kb: &kwm_config::Keyboard) -> Self {
        let options = (!kb.options.is_empty()).then(|| kb.options.clone());
        if !kb.layout.is_empty() || std::env::var_os("XKB_DEFAULT_LAYOUT").is_some() {
            return Self {
                model: String::new(),
                layout: kb.layout.clone(),
                variant: kb.variant.clone(),
                options,
            };
        }
        let mut xkb = system().clone();
        if options.is_some() {
            xkb.options = options;
        }
        xkb
    }

    pub fn as_config(&self) -> XkbConfig<'_> {
        XkbConfig {
            model: &self.model,
            layout: &self.layout,
            variant: &self.variant,
            options: self.options.clone(),
            ..XkbConfig::default()
        }
    }
}

/// The system keyboard setting, read once.
fn system() -> &'static Xkb {
    static SYSTEM: OnceLock<Xkb> = OnceLock::new();
    SYSTEM.get_or_init(|| match from_localed() {
        Ok(xkb) => {
            tracing::info!(?xkb, "keyboard layout from the system settings");
            xkb
        }
        Err(e) => {
            tracing::warn!("cannot read the system keyboard layout: {e}");
            Xkb::default()
        }
    })
}

fn from_localed() -> zbus::Result<Xkb> {
    let conn = zbus::blocking::Connection::system()?;
    let proxy = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.locale1",
        "/org/freedesktop/locale1",
        "org.freedesktop.locale1",
    )?;
    let get = |name: &str| proxy.get_property::<String>(name);
    let options = get("X11Options")?;
    Ok(Xkb {
        model: get("X11Model")?,
        layout: get("X11Layout")?,
        variant: get("X11Variant")?,
        options: (!options.is_empty()).then_some(options),
    })
}

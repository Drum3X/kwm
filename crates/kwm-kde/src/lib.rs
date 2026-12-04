//! KDE Wayland protocols (server side), generated from the definitions in `protocols/`, and
//! later the KWin-compatible DBus services.

#![allow(
    missing_docs,
    non_upper_case_globals,
    non_camel_case_types,
    unused_imports,
    clippy::all
)]

macro_rules! protocol {
    ($name:ident, $file:literal) => {
        pub mod $name {
            use wayland_server;
            use wayland_server::protocol::*;

            pub mod __interfaces {
                use wayland_server::protocol::__interfaces::*;
                wayland_scanner::generate_interfaces!($file);
            }
            use self::__interfaces::*;

            wayland_scanner::generate_server_code!($file);
        }
    };
}

protocol!(output_order, "protocols/kde-output-order-v1.xml");
protocol!(plasma_shell, "protocols/plasma-shell.xml");
protocol!(primary_output, "protocols/kde-primary-output-v1.xml");
protocol!(screen_edge, "protocols/kde-screen-edge-v1.xml");
protocol!(window_management, "protocols/plasma-window-management.xml");
protocol!(
    virtual_desktop,
    "protocols/org-kde-plasma-virtual-desktop.xml"
);

pub mod globalaccel;
mod qtkeys;

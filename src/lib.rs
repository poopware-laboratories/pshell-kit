// SPDX-License-Identifier: AGPL-3.0-or-later
//! The toolkit of pShellMaterial's apps: what an app is, how its items look, and a window of its own on
//! any other Linux desktop.

pub mod app;
pub mod draw;
pub mod page;
pub mod pen;
pub mod settings;
#[cfg(feature = "window")]
pub mod window;

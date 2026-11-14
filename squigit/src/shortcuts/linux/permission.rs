use anyhow::{ensure, Result};
use rune::{col, el, row, spacer, text, App, AppSpec, Cx, El, Pixels, WindowOptions};
use rune_kit::{Button, ButtonVariant};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

struct Permission {
    operation: String,
    bootstrap: bool,
    accepted: Arc<AtomicBool>,
    icon: Pixels,
}

fn init() -> Permission {
    let image = image::load_from_memory(crate::ICON)
        .expect("embedded Squigit icon")
        .into_rgba8();
    let icon = Pixels::new();
    icon.set(image.width(), image.height(), image.into_raw());
    Permission {
        operation: "install".into(),
        bootstrap: false,
        accepted: Arc::new(AtomicBool::new(false)),
        icon,
    }
}

fn view(state: &Permission, cx: &mut Cx<Permission>) -> El {
    let k = crate::settings::ui::kit(cx.system_dark());
    let (title, button) = match state.operation.as_str() {
        "update" => ("Update the Squigit shortcut?", "Update shortcut"),
        "remove" => ("Remove the Squigit shortcut?", "Remove shortcut"),
        _ => ("Install the Squigit shortcut?", "Install shortcut"),
    };
    let removing = state.operation == "remove";
    let mut body = col()
        .w_full()
        .h_full()
        .fill(k.c.page)
        .padding(24.0)
        .gap(16.0)
        .child(
            row()
                .gap(12.0)
                .center_y()
                .child(el().size(40.0, 40.0).pixels(&state.icon))
                .child(text(title).font(k.ty.ui_medium).color(k.c.text_base)),
        );
    let description = if removing {
        "This removes the global shortcut helper for every user on this computer. Your screenshots and settings stay in place."
    } else {
        "Hold Left Shift and tap Left Super to open the wheel anywhere."
    };
    body = body.child(
        text(description)
            .wrap()
            .w_full()
            .font(k.ty.body)
            .color(k.c.text_base),
    );
    if !removing {
        body = body
            .child(
                text("Squigit needs administrator approval to install a background helper that detects this gesture in your active, unlocked session. It observes keyboard and mouse events without recording or sending what you type.")
                    .wrap().w_full().font(k.ty.small).color(k.c.text_muted),
            )
            .child(
                text("Wayland also needs a desktop helper to place the wheel beside your pointer.")
                    .wrap().w_full().font(k.ty.small).color(k.c.text_muted),
            );
    }
    body.child(
        text(if state.bootstrap {
            "The next system prompt will name squigit-shortcut-setup. Approve it to continue."
        } else {
            "Your desktop will ask for administrator authentication to continue."
        })
        .wrap()
        .w_full()
        .font(k.ty.small)
        .color(k.c.text_muted),
    )
    .child(spacer())
    .child(
        row()
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(
                Button::new("Not now")
                    .on_press_tx(|_: &mut Permission, tx| tx.close_window())
                    .build(&k),
            )
            .child(
                Button::new(button)
                    .variant(if removing {
                        ButtonVariant::Danger
                    } else {
                        ButtonVariant::Contrast
                    })
                    .on_press_tx(|state: &mut Permission, tx| {
                        state.accepted.store(true, Ordering::Release);
                        tx.close_window();
                    })
                    .build(&k),
            ),
    )
}

pub fn run(arguments: &[String]) -> Result<ExitCode> {
    ensure!(
        matches!(arguments, [operation] | [operation, _] if matches!(operation.as_str(), "install" | "update" | "remove"))
            && arguments
                .get(1)
                .is_none_or(|argument| argument == "bootstrap"),
        "Invalid shortcut permission request"
    );
    let operation = arguments[0].clone();
    let bootstrap = arguments.len() == 2;
    let accepted = Arc::new(AtomicBool::new(false));
    let response = accepted.clone();
    App::new(AppSpec::new("Squigit shortcut", (540.0, 460.0), init, view))
        .init(move || Permission {
            operation,
            bootstrap,
            accepted,
            ..init()
        })
        .args(Vec::new())
        .window_options(WindowOptions {
            min_size: Some((540.0, 460.0)),
            resizable: false,
            ..Default::default()
        })
        .run();
    Ok(if response.load(Ordering::Acquire) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    })
}

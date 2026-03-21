//! Minimal Dioxus smokecheck — counter, text input, and checkbox.
//!
//! Does **not** depend on canwas; exists to verify the Dioxus + WASM
//! toolchain is working before touching the canvas library.

#![allow(non_snake_case)]

use dioxus::prelude::*;

fn main() {
    tracing_wasm::set_as_global_default();
    launch(App);
}

#[component]
fn App() -> Element {
    let mut count = use_signal(|| 0);
    let mut text_input = use_signal(|| String::new());
    let mut is_checked = use_signal(|| false);

    rsx! {
        div {
            style: "display: flex; flex-direction: column; align-items: center; justify-content: center; min-height: 100vh; font-family: system-ui, sans-serif; background-color: #f0f4f8; color: #333; padding: 2rem;",
            div {
                style: "background: white; padding: 3rem; border-radius: 12px; box-shadow: 0 4px 6px rgba(0,0,0,0.1); width: 100%; max-width: 400px;",
                h1 {
                    style: "margin-top: 0; color: #2c3e50; text-align: center;",
                    "Smokecheck"
                }
                p {
                    style: "color: #555; margin-bottom: 2rem; text-align: center;",
                    "Simple widget test."
                }

                // Counter Widget
                div {
                    style: "display: flex; align-items: center; justify-content: space-between; margin-bottom: 1.5rem; padding-bottom: 1.5rem; border-bottom: 1px solid #eee;",
                    span { style: "font-weight: bold;", "Counter:" }
                    div {
                        style: "display: flex; align-items: center; gap: 1rem;",
                        button {
                            style: "padding: 0.5rem 1rem; border: none; border-radius: 6px; background-color: #e74c3c; color: white; cursor: pointer;",
                            onclick: move |_| count -= 1,
                            "-"
                        }
                        span {
                            style: "font-size: 1.2rem; font-weight: bold; min-width: 2rem; text-align: center;",
                            "{count}"
                        }
                        button {
                            style: "padding: 0.5rem 1rem; border: none; border-radius: 6px; background-color: #2ecc71; color: white; cursor: pointer;",
                            onclick: move |_| count += 1,
                            "+"
                        }
                    }
                }

                // Text Input Widget
                div {
                    style: "display: flex; flex-direction: column; gap: 0.5rem; margin-bottom: 1.5rem; padding-bottom: 1.5rem; border-bottom: 1px solid #eee;",
                    label { style: "font-weight: bold;", "Text Input:" }
                    input {
                        style: "padding: 0.75rem; border: 1px solid #ccc; border-radius: 6px; font-size: 1rem;",
                        type: "text",
                        placeholder: "Type something...",
                        value: "{text_input}",
                        oninput: move |evt| text_input.set(evt.value())
                    }
                    div {
                        style: "font-size: 0.9rem; color: #666; min-height: 1.2rem;",
                        if !text_input.read().is_empty() {
                            "You typed: {text_input}"
                        }
                    }
                }

                // Checkbox Widget
                div {
                    style: "display: flex; align-items: center; gap: 0.75rem;",
                    input {
                        style: "width: 1.2rem; height: 1.2rem; cursor: pointer;",
                        type: "checkbox",
                        id: "check",
                        checked: "{is_checked}",
                        onchange: move |evt| is_checked.set(evt.value().parse().unwrap_or(false))
                    }
                    label {
                        style: "font-weight: bold; cursor: pointer;",
                        for: "check",
                        "Toggle me"
                    }
                    span {
                        style: "margin-left: auto; font-weight: bold;",
                        color: if is_checked() { "#2ecc71" } else { "#e74c3c" },
                        if is_checked() { "ON" } else { "OFF" }
                    }
                }
            }
        }
    }
}

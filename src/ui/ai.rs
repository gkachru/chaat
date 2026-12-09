//! Settings > AI: the local language model server for summaries
//! (docs/llm.md).

use super::widgets::{self, PointerControls as _, group, note};
use crate::app::{App, llm::TOKENS};
use crate::model::Action;
use crate::settings::Provider;
use crate::theme;

/// Shown while Chaat waits on the model server.
const WAIT_NOTE: &str = "The first request loads the model, which can take a minute.";

pub fn page(app: &mut App, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let palette = app.palette;
    note(
        ui,
        &palette,
        "Chaat can summarize unread conversations with a language model that runs on this computer, such as Ollama or LM Studio. Chaat only talks to a model on this computer, so message text never leaves it.",
    );

    group(ui, &palette, "Server");
    let mut provider = app.settings.llm.provider;
    ui.horizontal_wrapped(|ui| {
        for choice in Provider::ALL {
            ui.radio_hand(&mut provider, choice, choice.label());
        }
    });
    if provider != app.settings.llm.provider {
        actions.push(Action::SetLlmProvider(provider));
    }

    let custom = app.settings.llm.provider == Provider::Custom;
    ui.horizontal(|ui| {
        let width = ui.available_width() - 70.0;
        ui.add_enabled(
            custom,
            widgets::text_field(
                &mut app.llm_ui.url,
                "http://localhost:11434/v1",
                theme::regular(14.0),
            )
            .desired_width(width),
        );
        let changed = app.llm_ui.url.trim().trim_end_matches('/') != app.settings.llm.base_url;
        if ui
            .add_enabled(custom && changed, egui::Button::new("Save"))
            .clicked()
        {
            actions.push(Action::SaveLlmUrl(app.llm_ui.url.clone()));
        }
    });
    if let Some(error) = &app.llm_ui.url_error {
        ui.label(
            egui::RichText::new(error)
                .font(theme::regular(13.0))
                .color(palette.danger),
        );
    }

    if app.settings.llm.key_set {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("API key: Saved in the system's credential store.")
                    .font(theme::regular(13.0))
                    .color(palette.secondary),
            );
            if ui.button("Remove").clicked() {
                actions.push(Action::SetLlmKey(None));
            }
        });
    } else {
        ui.horizontal(|ui| {
            let width = ui.available_width() - 70.0;
            ui.add(
                widgets::text_field(
                    &mut app.llm_ui.key,
                    "API key, if the server needs one",
                    theme::regular(14.0),
                )
                .password(true)
                .desired_width(width),
            );
            let typed = !app.llm_ui.key.trim().is_empty();
            if ui.add_enabled(typed, egui::Button::new("Save")).clicked() {
                actions.push(Action::SetLlmKey(Some(app.llm_ui.key.clone())));
            }
        });
    }

    group(ui, &palette, "Model");
    let saved = app.llm_ui.url.trim().trim_end_matches('/') == app.settings.llm.base_url;
    ui.horizontal(|ui| {
        let width = ui.available_width() - 120.0;
        let response = ui.add(
            widgets::text_field(&mut app.llm_ui.model, "Model name", theme::regular(14.0))
                .desired_width(width),
        );
        if response.lost_focus() && app.llm_ui.model.trim() != app.settings.llm.model {
            actions.push(Action::SetLlmModel(app.llm_ui.model.clone()));
        }
        let ready = saved && !app.llm_ui.loading_models;
        if ui
            .add_enabled(ready, egui::Button::new("Load models"))
            .clicked()
        {
            actions.push(Action::LoadLlmModels);
        }
        if app.llm_ui.loading_models {
            widgets::spinner(ui, palette.secondary, 16.0, "Waiting for the model server");
        }
    });
    if app.llm_ui.loading_models {
        note(ui, &palette, WAIT_NOTE);
    }
    match &app.llm_ui.models {
        Some(Ok(models)) if models.is_empty() => note(ui, &palette, "The server lists no models."),
        Some(Ok(models)) => {
            let mut picked = None;
            egui::ComboBox::from_id_salt("llm-model")
                .selected_text("Pick a model")
                .width(260.0)
                .show_ui(ui, |ui| {
                    for model in models {
                        if ui
                            .selectable_label(*model == app.settings.llm.model, model)
                            .clicked()
                        {
                            picked = Some(model.clone());
                        }
                    }
                });
            if let Some(model) = picked {
                actions.push(Action::SetLlmModel(model));
            }
        }
        Some(Err(error)) => {
            ui.label(
                egui::RichText::new(error)
                    .font(theme::regular(13.0))
                    .color(palette.danger),
            );
        }
        None => {}
    }

    group(ui, &palette, "Answers");
    let mut temperature = app.settings.llm.temperature;
    let mut tokens = app.settings.llm.max_tokens;
    ui.horizontal(|ui| {
        ui.label("Temperature");
        ui.add(
            egui::DragValue::new(&mut temperature)
                .range(0.0..=crate::app::llm::MAX_TEMPERATURE)
                .speed(0.05)
                .fixed_decimals(2),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Max answer length (tokens)");
        ui.add(egui::DragValue::new(&mut tokens).range(TOKENS).speed(10));
    });
    if temperature != app.settings.llm.temperature || tokens != app.settings.llm.max_tokens {
        actions.push(Action::SetLlmParams {
            temperature,
            max_tokens: tokens,
        });
    }

    group(ui, &palette, "Connection");
    ui.horizontal(|ui| {
        let ready = saved && !app.llm_ui.testing;
        if ui
            .add_enabled(ready, egui::Button::new("Test connection"))
            .clicked()
        {
            actions.push(Action::TestLlm);
        }
        if app.llm_ui.testing {
            widgets::spinner(ui, palette.secondary, 16.0, "Waiting for the model");
            ui.label(
                egui::RichText::new("Waiting for the model…")
                    .font(theme::regular(13.0))
                    .color(palette.secondary),
            );
        }
        match &app.llm_ui.test {
            Some(Ok(())) => {
                ui.label(
                    egui::RichText::new("Connected")
                        .font(theme::regular(13.0))
                        .color(palette.success),
                );
            }
            Some(Err(error)) => {
                ui.label(
                    egui::RichText::new(error)
                        .font(theme::regular(13.0))
                        .color(palette.danger),
                );
            }
            None => {}
        }
    });

    if app.llm_ui.testing {
        note(ui, &palette, WAIT_NOTE);
    }

    if !app.settings.llm.model.is_empty() {
        group(ui, &palette, "Summaries");
        let mut auto = app.settings.llm.auto_summaries;
        if ui.checkbox_hand(&mut auto, "Automatic summaries").changed() {
            actions.push(Action::SetLlmAuto(auto));
        }
        note(
            ui,
            &palette,
            "Off by default. When on, Chaat asks the model for a summary as unread conversations arrive, instead of waiting for a click.",
        );
    }

    group(ui, &palette, "Never summarize");
    let never = never_list(app);
    if never.is_empty() {
        note(
            ui,
            &palette,
            "Nothing is excluded. Right-click a chat or channel to exclude it from summaries.",
        );
    }
    for (key, name) in never {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(name).font(theme::regular(14.0)));
            if ui.button("Remove").clicked() {
                actions.push(Action::NeverSummarize {
                    conversation: key,
                    never: false,
                });
            }
        });
    }
}

/// The active account's excluded chats and channels: the ID and a name to
/// show.
fn never_list(app: &App) -> Vec<(String, String)> {
    let account = app.id.as_deref().unwrap_or_default();
    let Some(list) = app.settings.llm.never_summarize.get(account) else {
        return Vec::new();
    };
    let me = app.me().to_owned();
    list.iter()
        .map(|key| {
            let name = app
                .chats
                .iter()
                .find(|chat| &chat.id == key)
                .map(|chat| chat.title(&me))
                .or_else(|| {
                    app.channels
                        .values()
                        .flatten()
                        .find(|channel| &channel.id == key)
                        .map(|channel| channel.name.clone())
                })
                .unwrap_or_else(|| "A conversation that is not listed".to_owned());
            (key.clone(), name)
        })
        .collect()
}

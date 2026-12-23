use mod_api::client::widgets::{Button, Outcome, TextField, WidgetId, Widgets};
use mod_api::{ClientHost, Text};

pub struct Chat {
    pub widgets: Widgets,
    pub field: WidgetId,
    send: WidgetId,
}

impl Chat {
    pub fn new(host: &dyn ClientHost, width: f32, height: f32) -> Self {
        let mut widgets = Widgets::new();
        let w = (width - 16.).clamp(80., 300.);
        let x = (width - w) / 2.;
        let y = (height / 2.).floor();
        let field = widgets.add_text_field(TextField::new([x, y, w, 20.], 250));
        let send = widgets.add_button(Button::new(
            [x + w - 68., y + 25., 68., 20.],
            Text::translate("helium_companion.party_send", vec![]),
        ));
        widgets.set_focus(host, Some(field));
        Self {
            widgets,
            field,
            send,
        }
    }

    pub fn message(&self, outcome: Outcome) -> Option<String> {
        if outcome != Outcome::Pressed(self.send) && outcome != Outcome::Submitted(self.field) {
            return None;
        }
        let s = self.widgets.text_field(self.field)?.value().trim();
        (!s.is_empty()).then(|| s.to_owned())
    }
}

use mikui::prelude::*;

fn counter(cx: Cx) -> impl Component {
    let count = cx.state(|| 0);
    View::new()
        .child(Text::new(format!("{}", count.get())))
        .child(Button::new("Add").on_press(move || count.update(|n| *n += 1)))
}

fn main() -> Result<(), MikuiError> {
    mikui::run(counter)
}

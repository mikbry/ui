use mikui::prelude::*;

struct Document {
    title: String,
    text: String,
}

fn editor(document: State<Document>) -> impl Component {
    TextField::new("")
        .accessible_name("Text")
        .value(document.read(|document| document.text.clone()))
        .on_change(move |text| document.update(|document| document.text = text))
}

fn preview(cx: Cx, document: State<Document>) -> impl Component {
    let zoom = cx.state(|| 100);
    View::new()
        .child(Text::new(document.read(|document| {
            format!("{} at {} %: {}", document.title, zoom.get(), document.text)
        })))
        .child(Button::new("Larger").on_press(move || zoom.update(|zoom| *zoom += 10)))
}

fn main() -> Result<(), MikuiError> {
    let app = Application::new()?;
    let document = app.state(Document {
        title: "Notes".into(),
        text: String::new(),
    });
    app.window(Window::new().title("Editor").view(move |_cx| editor(document)))
        .window(Window::new().title("Preview").view(move |cx| preview(cx, document)))
        .run()
}

use iced::{color, Element, mouse::Interaction, widget::{mouse_area, text}};

pub const LINK_COLOR: iced::Color = color!(0x4c8cff);

pub fn link<'a, Msg: Clone + 'a>(label: String, message: Msg) -> Element<'a, Msg> {
    mouse_area(text(label).color(LINK_COLOR))
        .on_press(message)
        .interaction(Interaction::Pointer)
        .into()
}

pub fn vtl_url(puuid: &str) -> String {
    format!("https://vtl.lol/id/{}", puuid)
}

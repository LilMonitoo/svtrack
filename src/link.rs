use iced::{color, Element, mouse::Interaction, widget::{mouse_area, text}};
use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};

const LINK_COLOR: iced::Color = color!(0x4c8cff);

pub fn link<'a, Msg: Clone + 'a>(label: String, message: Msg) -> Element<'a, Msg> {
    mouse_area(text(label).color(LINK_COLOR))
        .on_press(message)
        .interaction(Interaction::Pointer)
        .into()
}

pub fn vtl_url(puuid: &str) -> String {
    format!("https://vtl.lol/id/{}", puuid)
}

const RIOT_ID_SET: &AsciiSet = &CONTROLS.add(b' ').add(b'#').add(b'&')
    .add(b'"').add(b'<').add(b'>').add(b'/').add(b'\\');

pub fn trackergg_url(name: &str, tag: &str) -> String {
    format!(
        "https://tracker.gg/valorant/profile/riot/{}%23{}/overview",
        utf8_percent_encode(name, RIOT_ID_SET),
        utf8_percent_encode(tag, RIOT_ID_SET)
    )
}

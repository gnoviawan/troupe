use client::link::Status;

use super::connection::{self, Channel};

#[test]
fn the_lamp_names_the_worse_channel_and_a_host_offline_retry() {
    assert_eq!(
        connection::summary(Channel::Connected, Channel::Connected),
        "Connected"
    );
    assert_eq!(
        connection::summary(Channel::Reconnecting, Channel::Connected),
        "Control channel: reconnecting"
    );
    assert_eq!(
        connection::summary(Channel::Connected, Channel::Disconnected),
        "Terminal channel: disconnected"
    );
    assert_eq!(
        connection::summary(Channel::Connecting, Channel::Reconnecting),
        "Control channel: connecting; Terminal channel: reconnecting"
    );
    assert_eq!(
        connection::summary(Channel::HostOffline, Channel::Reconnecting),
        "Host offline"
    );
    assert_eq!(
        connection::tooltip(Channel::HostOffline, Channel::Connected),
        "Host offline. Select to retry."
    );
    assert_eq!(
        connection::worst(Channel::Connecting, Channel::Disconnected),
        Channel::Disconnected
    );
}

#[test]
fn a_short_reconnect_keeps_the_healthy_lamp() {
    let mut book = connection::Book::default();
    book.note_control(&Status::Live, 0.0);
    book.note_control(
        &Status::Reconnecting {
            tries: 1,
            delay_s: 0.5,
        },
        2.0,
    );
    assert_eq!(
        book.shown(2.5).0,
        Channel::Connected,
        "inside the one second grace"
    );
    assert_eq!(book.shown(3.0).0, Channel::Reconnecting);
    book.note_control(&Status::HostOffline, 4.0);
    assert_eq!(
        book.shown(4.0).0,
        Channel::HostOffline,
        "host offline shows at once"
    );
}

#[test]
fn the_lamp_wakes_at_the_earlier_grace() {
    let mut book = connection::Book::default();
    book.note_control(&Status::Live, 0.0);
    book.note_terminal(&Status::Live, 0.0);
    book.note_terminal(
        &Status::Reconnecting {
            tries: 1,
            delay_s: 1.0,
        },
        1.0,
    );
    book.note_control(
        &Status::Reconnecting {
            tries: 1,
            delay_s: 1.0,
        },
        1.5,
    );
    assert_eq!(book.next_wake(1.6), Some(2.0), "the terminal grace ends first");
}

#[test]
fn an_unknown_terminal_channel_counts_as_connected() {
    let book = connection::Book::default();
    assert_eq!(book.shown(0.0).1, Channel::Connected);
}

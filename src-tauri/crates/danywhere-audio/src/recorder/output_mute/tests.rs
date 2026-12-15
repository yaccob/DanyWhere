use super::*;
use crate::recorder::fake_microphone::FakeOutput;

#[test]
fn a_notes_entry_holds_the_device_and_its_state_and_reads_back() {
    for before in [Before::Muted, Before::Unmuted, Before::Unknown] {
        let muted = Muted {
            device: "pulseaudio:alsa_output.usb-Headset-00.analog-stereo".to_string(),
            before,
        };
        assert_eq!(Muted::from_text(&muted.to_text()), Some(muted));
    }
    assert_eq!(
        Muted {
            device: "wasapi:{0.0.0.00000000}.{abc}".to_string(),
            before: Before::Unmuted,
        }
        .to_text(),
        "device=wasapi:{0.0.0.00000000}.{abc}\nbefore=unmuted\n"
    );
}

#[test]
fn an_entry_without_its_device_or_state_doesnt_read() {
    for text in [
        "",
        "device=fake:speakers\n",
        "before=unmuted\n",
        "device=\nbefore=unmuted\n",
        "device=fake:speakers\nbefore=loud\n",
    ] {
        assert_eq!(Muted::from_text(text), None, "{text:?}");
    }
}

#[test]
fn an_output_whose_mute_cant_be_read_is_unmuted_at_the_end_as_always() {
    // `None` from `read`: the sound is never left muted by DanyWhere.
    let output = FakeOutput::default();
    let mut keeper = MuteKeeper::new(&output.port());
    keeper.ours = Some(Muted {
        device: "fake:unreadable".to_string(),
        before: Before::Unknown,
    });
    keeper.end(true);
    assert_eq!(output.changes(), vec![false]);
    assert_eq!(output.note_text(), None);
    // While a device whose mute was read before and is away now waits.
    keeper.ours = Some(Muted {
        device: "fake:away".to_string(),
        before: Before::Unmuted,
    });
    keeper.end(true);
    assert_eq!(
        output.note_text().as_deref(),
        Some("device=fake:away\nbefore=unmuted\n")
    );
}

#[test]
fn a_lifted_mute_ends_without_a_second_unmute() {
    let output = FakeOutput::default();
    let mut keeper = MuteKeeper::new(&output.port());
    assert_eq!(keeper.mute(), Some(Before::Unmuted));
    keeper.lift();
    keeper.end(false);
    assert_eq!(output.changes(), vec![true, false]);
    assert_eq!(output.note_text(), None);
}

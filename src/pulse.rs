//! Linux: the sound devices as the desktop shows them. ALSA, which plays the sound, only knows entries like
//! "sysdefault:CARD=PCH" or "front:CARD=PCH,DEV=0", and nothing about Bluetooth. PulseAudio and PipeWire have the real
//! list, so with one of them running the song plays to the default device and is then sent on to the chosen one.
//! (`pactl` works with both. Nothing here is called on other systems.)
use std::process::{Command, Stdio};
use std::time::Duration;

/// what the server takes for "whatever the system uses"
const DEFAULT: &str = "@DEFAULT_SINK@";

fn pactl(args: &[&str]) -> Option<String> {
    // (its words are translated otherwise)
    let out = Command::new("pactl").args(args).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Every device with its name for the server and its name for people. `None` without a sound server.
pub fn sinks() -> Option<Vec<(String, String)>> {
    Some(parse_sinks(&pactl(&["list", "sinks"])?)).filter(|s| !s.is_empty())
}

fn parse_sinks(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        // (one tab: the properties further in have names as well)
        if let Some(n) = line.strip_prefix("\tName: ") {
            out.push((n.trim().to_string(), n.trim().to_string()));
        } else if let (Some(d), Some(last)) = (line.strip_prefix("\tDescription: "), out.last_mut()) {
            if !d.trim().is_empty() && d.trim() != "(null)" {
                last.1 = d.trim().to_string();
            }
        }
    }
    out
}

/// The number of this program's stream, and the number of the device it plays on.
fn own_stream(text: &str, pid: u32, program: &str) -> Option<(u32, u32)> {
    let (by_pid, by_name) = (format!("application.process.id = \"{pid}\""), format!("node.name = \"alsa_playback.{program}\""));
    text.split("Sink Input #")
        .skip(1)
        .filter(|b| {
            let mut lines = b.lines().map(str::trim);
            // PipeWire's plugin for ALSA does not always say which process it is
            if b.contains("application.process.id") { lines.any(|l| l == by_pid) } else { lines.any(|l| l == by_name) }
        })
        .filter_map(|b| {
            let sink = b.lines().find_map(|l| l.strip_prefix("\tSink: "))?;
            Some((b.lines().next()?.trim().parse().ok()?, sink.trim().parse().ok()?))
        })
        // (one that was just closed can still be there, with a lower number)
        .max()
}

fn stream() -> Option<(u32, u32)> {
    let exe = std::env::current_exe().ok()?;
    own_stream(&pactl(&["list", "sink-inputs"])?, std::process::id(), &exe.file_name()?.to_string_lossy())
}

/// Sends this program's sound to a device ("" = the system's). It has to be playing already.
pub fn send_to(sink: &str) -> bool {
    let sink = if sink.is_empty() { DEFAULT } else { sink };
    // the server takes a moment to know a new stream
    for _ in 0..12 {
        if let Some((n, _)) = stream() {
            return pactl(&["move-sink-input", &n.to_string(), sink]).is_some();
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    false
}

/// the name of the device this program plays on
#[cfg(test)]
pub fn playing_on() -> Option<String> {
    let (_, at) = stream()?;
    let short = pactl(&["list", "short", "sinks"])?;
    short.lines().find_map(|l| {
        let mut parts = l.split('\t');
        (parts.next()?.parse() == Ok(at)).then(|| parts.next().map(String::from))?
    })
}

/// Without a sound server: a readable name for an ALSA entry, or `None` for one that is only a detour to the same
/// device (each card has a dozen). `cards` is the text of /proc/asound/cards.
pub fn alsa_label(name: &str, cards: &str) -> Option<String> {
    let (kind, args) = name.split_once(':')?;
    let arg = |key: &str| args.split(',').find_map(|a| a.strip_prefix(key));
    let card = arg("CARD=")?;
    // " 0 [PCH            ]: HDA-Intel - HDA Intel PCH"
    let long = cards.lines().find_map(|l| {
        let (id, rest) = l.split_once('[')?.1.split_once(']')?;
        (id.trim() == card).then(|| rest.split_once(" - ").map(|(_, n)| n.trim().to_string()))?
    });
    let long = long.unwrap_or_else(|| card.to_string());
    match kind {
        "sysdefault" => Some(long),
        "hdmi" => Some(format!("{long} (HDMI {})", arg("DEV=").and_then(|d| d.parse::<u32>().ok()).unwrap_or(0) + 1)),
        "iec958" => Some(format!("{long} (digital)")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_have_the_names_people_know() {
        let text = "Sink #55\n\tState: RUNNING\n\tName: alsa_output.pci-0000_00_1f.3.analog-stereo\n\tDescription: Built-in Audio Analog Stereo\n\tDriver: PipeWire\n\tProperties:\n\t\tdevice.description = \"Built-in Audio\"\n\t\tName: no\n\nSink #60\n\tState: SUSPENDED\n\tName: bluez_output.AA_BB.1\n\tDescription: WH-1000XM4\n\nSink #61\n\tName: bare\n\tDescription: (null)\n";
        let want = [("alsa_output.pci-0000_00_1f.3.analog-stereo", "Built-in Audio Analog Stereo"), ("bluez_output.AA_BB.1", "WH-1000XM4"), ("bare", "bare")];
        assert_eq!(parse_sinks(text), want.map(|(a, b)| (a.to_string(), b.to_string())));
        assert!(parse_sinks("").is_empty());
    }

    #[test]
    fn only_our_own_stream_is_moved() {
        let block = |n: u32, sink: u32, props: &str| format!("Sink Input #{n}\n\tDriver: x\n\tClient: 1\n\tSink: {sink}\n\tProperties:\n{props}\n");
        let pid = |p: u32| format!("\t\tapplication.name = \"x\"\n\t\tapplication.process.id = \"{p}\"\n");
        let text = [block(3, 1, &pid(77)), block(9, 2, &pid(777)), block(5, 4, &pid(77))].concat();
        assert_eq!(own_stream(&text, 77, "sloppify"), Some((5, 4)));
        assert_eq!(own_stream(&text, 7, "sloppify"), None);
        let named = block(8, 2, "\t\tnode.name = \"alsa_playback.sloppify\"\n");
        assert_eq!(own_stream(&named, 7, "sloppify"), Some((8, 2)));
        assert_eq!(own_stream(&named, 7, "other"), None);
    }

    #[test]
    fn alsa_entries_become_readable() {
        let cards = " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0xb1610000 irq 145\n 1 [Solo           ]: USB-Audio - Scarlett Solo USB\n";
        let label = |n: &str| alsa_label(n, cards);
        assert_eq!(label("sysdefault:CARD=PCH").as_deref(), Some("HDA Intel PCH"));
        assert_eq!(label("sysdefault:CARD=Solo").as_deref(), Some("Scarlett Solo USB"));
        assert_eq!(label("hdmi:CARD=PCH,DEV=1").as_deref(), Some("HDA Intel PCH (HDMI 2)"));
        assert_eq!(label("sysdefault:CARD=New").as_deref(), Some("New"));
        for detour in ["default", "pulse", "front:CARD=PCH,DEV=0", "surround51:CARD=PCH,DEV=0", "dmix:CARD=PCH,DEV=0"] {
            assert_eq!(label(detour), None, "{detour}");
        }
    }
}

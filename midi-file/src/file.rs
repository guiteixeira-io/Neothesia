use crate::{MidiTrack, program_track::ProgramTrack, tempo_track::TempoTrack};
use midly::{Format, MetaMessage, Smf, Timing, TrackEventKind};
use std::{fs, path::Path, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeSignature {
    /// Position in quarter notes where it starts
    pub quarters: f64,
    pub numerator: u8,
    pub denominator: u8,
}

impl TimeSignature {
    pub const COMMON: Self = Self {
        quarters: 0.0,
        numerator: 4,
        denominator: 4,
    };

    pub fn measure_quarters(&self) -> f64 {
        self.numerator as f64 * 4.0 / self.denominator as f64
    }
}

#[derive(Debug, Clone)]
pub struct Measure {
    /// Position in quarter notes
    pub quarters: f64,
    pub time_signature: TimeSignature,
}

#[derive(Debug, Clone)]
pub struct MidiFile {
    pub name: String,
    pub format: Format,
    pub tracks: Arc<[MidiTrack]>,
    pub program_track: ProgramTrack,
    pub tempo_track: TempoTrack,
    pub measures: Arc<[std::time::Duration]>,
    /// Musical counterpart of `measures`
    pub bars: Arc<[Measure]>,
    /// Sharps (positive) or flats (negative), if the file says so
    pub key_signature: Option<i8>,
}

impl MidiFile {
    pub fn new<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let name = path
            .as_ref()
            .file_name()
            .ok_or(String::from("File not found"))?
            .to_string_lossy()
            .to_string();

        let data = match fs::read(path) {
            Ok(buff) => buff,
            Err(_) => return Err(String::from("Could Not Open File")),
        };

        let smf = match Smf::parse(&data) {
            Ok(smf) => smf,
            Err(_) => return Err(String::from("Midi Parsing Error (midly lib)")),
        };

        Self::from_parsed_smf(name, &smf)
    }

    pub fn from_smf(name: impl Into<String>, smf: &Smf<'_>) -> Result<Self, String> {
        Self::from_parsed_smf(name.into(), smf)
    }

    fn from_parsed_smf(name: String, smf: &Smf<'_>) -> Result<Self, String> {
        let u_per_quarter_note: u16 = match smf.header.timing {
            Timing::Metrical(t) => t.as_int(),
            Timing::Timecode(_fps, _u) => {
                return Err(String::from("Midi With Timecode Timing, Not Supported!"));
            }
        };

        if smf.tracks.is_empty() {
            return Err(String::from("Midi File Has No Tracks"));
        }

        let tempo_track = TempoTrack::build(&smf.tracks, u_per_quarter_note);

        let mut track_color_id = 0;
        let tracks: Vec<MidiTrack> = smf
            .tracks
            .iter()
            .enumerate()
            .map(|(id, events)| {
                let track = MidiTrack::new(id, track_color_id, &tempo_track, events);

                if !track.notes.is_empty() {
                    track_color_id += 1;
                }

                track
            })
            .collect();

        let mut signatures = Vec::new();
        let mut key_signature = None;
        for events in smf.tracks.iter() {
            let mut pulses = 0u64;
            for event in events {
                pulses += event.delta.as_int() as u64;
                match event.kind {
                    TrackEventKind::Meta(MetaMessage::TimeSignature(num, den, _, _))
                        if num > 0 && den < 7 =>
                    {
                        signatures.push(TimeSignature {
                            quarters: pulses as f64 / u_per_quarter_note as f64,
                            numerator: num,
                            denominator: 1 << den,
                        });
                    }
                    TrackEventKind::Meta(MetaMessage::KeySignature(sharps, _)) => {
                        key_signature.get_or_insert(sharps.clamp(-7, 7));
                    }
                    _ => {}
                }
            }
        }
        signatures.sort_by(|a, b| a.quarters.total_cmp(&b.quarters));

        let mut bars = Vec::new();
        let measures = {
            let last_note_end = tracks
                .iter()
                .fold(std::time::Duration::ZERO, |last, track| {
                    if let Some(note) = track.notes.last() {
                        last.max(note.start + note.duration)
                    } else {
                        last
                    }
                });

            let ppq = u_per_quarter_note as f64;
            let mut masures = Vec::new();
            let mut quarters = 0.0;
            let mut time = std::time::Duration::ZERO;
            let mut first = true;
            while time <= last_note_end {
                let time_signature = signatures
                    .iter()
                    .rev()
                    .find(|s| s.quarters <= quarters + 1e-6)
                    .copied()
                    .unwrap_or(TimeSignature::COMMON);
                if !first {
                    quarters += time_signature.measure_quarters();
                }
                first = false;
                time = tempo_track.pulses_to_duration((quarters * ppq).round() as u64);
                masures.push(time);
                bars.push(Measure {
                    quarters,
                    time_signature: signatures
                        .iter()
                        .rev()
                        .find(|s| s.quarters <= quarters + 1e-6)
                        .copied()
                        .unwrap_or(TimeSignature::COMMON),
                });
            }

            masures
        };

        let program_track = ProgramTrack::new(&tracks);

        Ok(Self {
            name,
            format: smf.header.format,
            tracks: tracks.into(),
            program_track,
            tempo_track,
            measures: measures.into(),
            bars: bars.into(),
            key_signature,
        })
    }
}

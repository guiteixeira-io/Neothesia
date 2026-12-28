//! Turns a MIDI song into pages of piano sheet music (layout only, no drawing)

use midi_file::{MidiFile, TimeSignature};

use crate::fingering::{Fingering, Hand, HandAssignment};

/// Ticks per quarter note of the written score
pub const TICKS: i64 = 48;

/// Written note values, longest first
const VALUES: [i64; 10] = [192, 144, 96, 72, 48, 36, 24, 18, 12, 6];

pub const RIGHT: usize = 0;
pub const LEFT: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clef {
    Treble,
    Bass,
}

impl Clef {
    /// Diatonic step of the bottom line (E4 and G2)
    pub fn bottom_step(self) -> i32 {
        match self {
            Clef::Treble => 30,
            Clef::Bass => 18,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputNote {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub staff: usize,
    pub finger: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    /// 0 is the bottom line of the staff, 1 the space above it, 8 the top line
    pub position: i32,
    /// -1 flat, 0 natural, 1 sharp
    pub accidental: Option<i8>,
    pub finger: Option<u8>,
}

/// A chord, or a rest when it has no heads
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Ticks from the start of the measure
    pub onset: i64,
    /// Written value in ticks
    pub value: i64,
    pub heads: Vec<Head>,
    /// Elements sharing an id are joined by a beam
    pub beam: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct Measure {
    pub start_quarters: f64,
    pub ticks: i64,
    pub time_signature: TimeSignature,
    pub staves: [Vec<Element>; 2],
}

#[derive(Debug, Clone)]
pub struct Score {
    /// Sharps (positive) or flats (negative)
    pub key: i8,
    pub clefs: [Clef; 2],
    pub measures: Vec<Measure>,
}

impl Score {
    pub fn from_midi(
        file: &MidiFile,
        parts: &[(usize, HandAssignment)],
        fingering: &Fingering,
        show_fingers: bool,
    ) -> Self {
        let tempo = &file.tempo_track;
        let notes: Vec<InputNote> = file
            .tracks
            .iter()
            .filter(|t| parts.iter().any(|(id, _)| *id == t.track_id))
            .flat_map(|t| t.notes.iter())
            .filter(|n| n.channel != 9)
            .map(|n| {
                let fingered = fingering.get(n);
                let staff = match fingered.map(|f| f.hand) {
                    Some(Hand::Left) => LEFT,
                    Some(Hand::Right) => RIGHT,
                    None if n.note < 60 => LEFT,
                    None => RIGHT,
                };
                InputNote {
                    start: tempo.quarters_at(n.start),
                    end: tempo.quarters_at(n.end),
                    pitch: n.note,
                    staff,
                    finger: fingered.filter(|_| show_fingers).map(|f| f.finger),
                }
            })
            .collect();

        let bars: Vec<(f64, TimeSignature)> = file
            .bars
            .iter()
            .map(|b| (b.quarters, b.time_signature))
            .collect();

        Self::new(&notes, &bars, file.key_signature)
    }

    pub fn new(notes: &[InputNote], bars: &[(f64, TimeSignature)], key: Option<i8>) -> Self {
        let key = key.unwrap_or_else(|| guess_key(notes));

        let mut left: Vec<u8> = notes
            .iter()
            .filter(|n| n.staff == LEFT)
            .map(|n| n.pitch)
            .collect();
        left.sort_unstable();
        let left_clef = match left.get(left.len() / 2) {
            Some(&median) if median >= 60 => Clef::Treble,
            _ => Clef::Bass,
        };
        let clefs = [Clef::Treble, left_clef];

        // (onset, end) in score ticks
        let mut snapped: Vec<(i64, i64, InputNote)> = notes
            .iter()
            .map(|n| (snap(n.start), snap(n.end), *n))
            .collect();
        snapped.sort_by_key(|(onset, _, n)| (*onset, n.pitch, n.staff));
        // Some files repeat a note, one head is enough
        snapped.dedup_by_key(|(onset, _, n)| (*onset, n.pitch, n.staff));

        let mut beam_id = 0;
        let measures = bars
            .iter()
            .map(|&(start_quarters, time_signature)| {
                let start = (start_quarters * TICKS as f64).round() as i64;
                let ticks = (time_signature.measure_quarters() * TICKS as f64).round() as i64;
                let from = snapped.partition_point(|n| n.0 < start);
                let to = snapped.partition_point(|n| n.0 < start + ticks);

                // Accidentals last until the end of the measure
                let mut altered = std::collections::HashMap::new();

                let staves = [RIGHT, LEFT].map(|staff| {
                    let notes: Vec<_> = snapped[from..to]
                        .iter()
                        .filter(|n| n.2.staff == staff)
                        .collect();
                    let mut elements = Vec::new();
                    let mut cursor = 0;
                    let mut id = 0;

                    while id < notes.len() {
                        let onset = notes[id].0;
                        let next = id + notes[id..].partition_point(|n| n.0 == onset);
                        let chord = &notes[id..next];
                        id = next;

                        let onset = onset - start;
                        rests(&mut elements, cursor, onset);

                        let gap = notes.get(next).map_or(ticks, |n| n.0 - start) - onset;
                        let held = chord.iter().map(|n| n.1 - start - onset).max().unwrap_or(0);
                        // Short articulation is written legato, real silences become rests
                        let length = if held * 2 >= gap { gap } else { held };
                        let value = value_for(length);

                        let mut heads: Vec<Head> = Vec::new();
                        for (_, _, note) in chord {
                            let (step, alter) = spell(note.pitch, key);
                            let current = altered
                                .entry(step)
                                .or_insert_with(|| key_alter(step.rem_euclid(7), key));
                            let accidental = (*current != alter).then_some(alter);
                            *current = alter;
                            heads.push(Head {
                                position: step - clefs[staff].bottom_step(),
                                accidental,
                                finger: note.finger,
                            });
                        }

                        elements.push(Element {
                            onset,
                            value,
                            heads,
                            beam: None,
                        });
                        cursor = onset + value;
                    }

                    if elements.is_empty() {
                        elements.push(Element {
                            onset: 0,
                            value: 192,
                            heads: Vec::new(),
                            beam: None,
                        });
                    } else {
                        rests(&mut elements, cursor, ticks);
                    }

                    beam(&mut elements, beat_ticks(time_signature), &mut beam_id);
                    elements
                });

                Measure {
                    start_quarters,
                    ticks,
                    time_signature,
                    staves,
                }
            })
            .collect();

        Self {
            key,
            clefs,
            measures,
        }
    }

    /// Measure being played and the tick inside it
    pub fn position(&self, quarters: f64) -> (usize, i64) {
        let id = self
            .measures
            .partition_point(|m| m.start_quarters <= quarters + 1e-3)
            .saturating_sub(1);
        let start = self.measures.get(id).map_or(0.0, |m| m.start_quarters);
        (id, ((quarters - start) * TICKS as f64).floor() as i64)
    }
}

/// Nearest 32nd note, or triplet when that fits clearly better
fn snap(quarters: f64) -> i64 {
    let ticks = quarters * TICKS as f64;
    let straight = (ticks / 6.0).round() * 6.0;
    let triplet = (ticks / 16.0).round() * 16.0;
    if (ticks - triplet).abs() + 1.5 < (ticks - straight).abs() {
        triplet as i64
    } else {
        straight as i64
    }
}

fn value_for(length: i64) -> i64 {
    match length {
        // Triplets are written with their plain note
        32 => 48,
        16 => 24,
        8 => 12,
        _ => VALUES.into_iter().find(|v| *v <= length).unwrap_or(6),
    }
}

fn rests(elements: &mut Vec<Element>, mut from: i64, to: i64) {
    // Leftovers shorter than a 16th are only timing noise
    while to - from >= 12 {
        let value = value_for(to - from);
        elements.push(Element {
            onset: from,
            value,
            heads: Vec::new(),
            beam: None,
        });
        from += value;
    }
}

/// Length of the group of notes that a beam may join
fn beat_ticks(signature: TimeSignature) -> i64 {
    if signature.denominator >= 8 && signature.numerator % 3 == 0 {
        TICKS * 3 / 2
    } else {
        TICKS
    }
}

fn beam(elements: &mut [Element], beat: i64, next_id: &mut usize) {
    let beamable = |e: &Element| !e.heads.is_empty() && e.value < TICKS;
    let mut start = 0;
    while start < elements.len() {
        let group = elements[start].onset / beat;
        let len = elements[start..]
            .iter()
            .take_while(|e| beamable(e) && e.onset / beat == group)
            .count();
        if len >= 2 {
            for element in &mut elements[start..start + len] {
                element.beam = Some(*next_id);
            }
            *next_id += 1;
        }
        start += len.max(1);
    }
}

/// How the key signature alters a letter (0 = C ... 6 = B)
fn key_alter(letter: i32, key: i8) -> i8 {
    const SHARPS: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
    let count = key.unsigned_abs().min(7) as usize;
    if key > 0 && SHARPS[..count].contains(&letter) {
        1
    } else if key < 0 && SHARPS[7 - count..].contains(&letter) {
        -1
    } else {
        0
    }
}

/// Diatonic step (7 per octave, C4 = 28) and alteration of a pitch
fn spell(pitch: u8, key: i8) -> (i32, i8) {
    const NATURAL: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    let pitch = pitch as i32;
    let class = pitch % 12;

    let letter_with = |alter: &dyn Fn(i32) -> i8| {
        (0..7).find_map(|letter| {
            let alter = alter(letter);
            ((NATURAL[letter as usize] + alter as i32).rem_euclid(12) == class)
                .then_some((letter, alter))
        })
    };

    let (letter, alter) = letter_with(&|letter| key_alter(letter, key))
        .or_else(|| letter_with(&|_| 0))
        .or_else(|| letter_with(&|_| if key >= 0 { 1 } else { -1 }))
        .unwrap_or((0, 0));

    let octave = (pitch - alter as i32).div_euclid(12) - 1;
    (octave * 7 + letter, alter)
}

/// Key whose scale leaves out the fewest notes
fn guess_key(notes: &[InputNote]) -> i8 {
    const SCALE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    (-6i8..=6)
        .min_by_key(|&key| {
            let outside = notes
                .iter()
                .filter(|n| !SCALE.contains(&(n.pitch as i32 - 7 * key as i32).rem_euclid(12)))
                .count();
            (outside, key.unsigned_abs())
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(start: f64, end: f64, pitch: u8, staff: usize) -> InputNote {
        InputNote {
            start,
            end,
            pitch,
            staff,
            finger: None,
        }
    }

    const SIX_EIGHT: TimeSignature = TimeSignature {
        quarters: 0.0,
        numerator: 6,
        denominator: 8,
    };

    #[test]
    fn six_eight_sixteenths_are_beamed_in_two_groups() {
        let notes: Vec<_> = (0..12)
            .map(|i| note(i as f64 * 0.25, i as f64 * 0.25 + 0.24, 78, RIGHT))
            .collect();
        let score = Score::new(&notes, &[(0.0, SIX_EIGHT)], Some(4));
        let staff = &score.measures[0].staves[RIGHT];
        assert_eq!(staff.len(), 12);
        assert!(staff.iter().all(|e| e.value == 12));
        assert_eq!(staff[0].beam, staff[5].beam);
        assert_ne!(staff[5].beam, staff[6].beam);
        // F# is in E major, so no accidental is written
        assert_eq!(staff[0].heads[0].accidental, None);
    }

    #[test]
    fn accidental_is_written_once_per_measure() {
        let notes = [
            note(0.0, 1.0, 61, RIGHT),
            note(1.0, 2.0, 61, RIGHT),
            note(2.0, 3.0, 60, RIGHT),
        ];
        let score = Score::new(&notes, &[(0.0, TimeSignature::COMMON)], Some(0));
        let written: Vec<_> = score.measures[0].staves[RIGHT]
            .iter()
            .filter_map(|e| e.heads.first())
            .map(|h| h.accidental)
            .collect();
        assert_eq!(written, [Some(1), None, Some(0)]);
    }

    #[test]
    fn silence_becomes_a_rest_and_empty_staff_a_whole_rest() {
        let notes = [note(2.0, 4.0, 72, RIGHT)];
        let score = Score::new(&notes, &[(0.0, TimeSignature::COMMON)], Some(0));
        let measure = &score.measures[0];
        assert!(measure.staves[RIGHT][0].heads.is_empty());
        assert_eq!(measure.staves[RIGHT][0].value, 96);
        assert_eq!(measure.staves[LEFT][0].value, 192);
    }

    #[test]
    fn key_is_guessed_from_the_notes() {
        let notes: Vec<_> = [64, 66, 68, 69, 71, 73, 75]
            .iter()
            .map(|&p| note(0.0, 1.0, p, RIGHT))
            .collect();
        assert_eq!(guess_key(&notes), 4);
    }

    #[test]
    fn repeated_note_gets_one_head() {
        let notes = [note(0.0, 4.0, 72, RIGHT), note(0.0, 4.0, 72, RIGHT)];
        let score = Score::new(&notes, &[(0.0, TimeSignature::COMMON)], Some(0));
        assert_eq!(score.measures[0].staves[RIGHT][0].heads.len(), 1);
    }

    #[test]
    fn position_picks_the_measure() {
        let bars = [(0.0, TimeSignature::COMMON), (4.0, TimeSignature::COMMON)];
        let score = Score::new(&[], &bars, Some(0));
        assert_eq!(score.position(5.0), (1, 48));
    }
}

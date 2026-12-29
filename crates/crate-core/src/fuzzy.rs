// SPDX-FileCopyrightText: 2017 Forrest Smith
// SPDX-FileCopyrightText: 2020 Waqar Ahmed
// SPDX-FileCopyrightText: 2026 Aiden2711
// SPDX-License-Identifier: LGPL-2.0-or-later
//
// A Rust port of Kate's apps/lib/kfts_fuzzy_match.h, under that file's licence.

/// Port of Kate's `apps/lib/kfts_fuzzy_match.h` (`fts_fuzzy_match`).
/// Exact scoring constants preserved so Quick Open ranking matches Kate.
pub fn fuzzy_match(pattern: &str, text: &str) -> Option<i32> {
    if pattern.is_empty() {
        return Some(0);
    }
    let p_chars: Vec<char> = pattern.chars().collect();
    let s_chars: Vec<char> = text.chars().collect();

    if p_chars.len() == 1 {
        let target = p_chars[0].to_ascii_lowercase();
        let found = s_chars
            .iter()
            .position(|c| c.to_ascii_lowercase() == target)?;
        let mut score = 250 - found as i32;
        if s_chars[found] == p_chars[0] {
            score += 1;
        }
        return Some(score);
    }

    // Fast subsequence pre-check
    let mut pi = 0usize;
    for &sc in &s_chars {
        if pi < p_chars.len() && sc.to_ascii_lowercase() == p_chars[pi].to_ascii_lowercase() {
            pi += 1;
        }
    }
    if pi != p_chars.len() {
        return None;
    }

    let mut out_score = 0;
    let mut total_matches = 0;
    let mut recursion_count = 0;
    let mut matches = [0u8; 256];
    let ok = fuzzy_recursive(
        &p_chars,
        0,
        &s_chars,
        0,
        &mut out_score,
        &[],
        &mut matches,
        0,
        &mut total_matches,
        &mut recursion_count,
    );
    if ok {
        Some(out_score)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn fuzzy_recursive(
    pattern: &[char],
    mut p_idx: usize,
    str_chars: &[char],
    mut s_idx: usize,
    out_score: &mut i32,
    src_matches: &[u8],
    matches: &mut [u8; 256],
    mut next_match: usize,
    total_matches: &mut i32,
    recursion_count: &mut i32,
) -> bool {
    const RECURSION_LIMIT: i32 = 10;
    const MAX_MATCHES: usize = 256;

    *recursion_count += 1;
    if *recursion_count >= RECURSION_LIMIT {
        return false;
    }
    if p_idx == pattern.len() || s_idx == str_chars.len() {
        return false;
    }

    let mut recursive_match = false;
    let mut best_recursive_score = 0i32;
    let mut best_recursive_matches = [0u8; 256];

    let mut first_match = true;
    while p_idx < pattern.len() && s_idx < str_chars.len() {
        if pattern[p_idx].to_ascii_lowercase() == str_chars[s_idx].to_ascii_lowercase() {
            if next_match >= MAX_MATCHES {
                return false;
            }
            if first_match && !src_matches.is_empty() {
                let copy_len = src_matches.len().min(MAX_MATCHES);
                matches[..copy_len].copy_from_slice(&src_matches[..copy_len]);
                first_match = false;
            }
            let mut rec_matches = [0u8; 256];
            let mut rec_score = 0i32;
            let snapshot_len = next_match.min(MAX_MATCHES);
            let snapshot: Vec<u8> = matches[..snapshot_len].to_vec();
            if fuzzy_recursive(
                pattern,
                p_idx,
                str_chars,
                s_idx + 1,
                &mut rec_score,
                &snapshot,
                &mut rec_matches,
                next_match,
                total_matches,
                recursion_count,
            ) {
                if !recursive_match || rec_score > best_recursive_score {
                    best_recursive_matches = rec_matches;
                    best_recursive_score = rec_score;
                }
                recursive_match = true;
            }
            matches[next_match] = (s_idx.min(255)) as u8;
            next_match += 1;
            p_idx += 1;
        }
        s_idx += 1;
    }

    let matched = p_idx == pattern.len();
    if matched {
        // Scoring (exact constants from kfts_fuzzy_match.h)
        let mut score = 100i32;
        let unmatched = str_chars.len() as i32 - next_match as i32;
        score -= unmatched;

        if next_match > 0 {
            score -= matches[0] as i32; // leading penalty
        }

        let mut all_consecutive = next_match >= 4;
        let mut in_sep_seq = false;
        let mut non_begin_seq_bonus = 10i32;

        if next_match > 0 {
            let first = matches[0] as usize;
            if first == 0 {
                score += 15 + 25;
                in_sep_seq = true;
            } else {
                let neighbor = str_chars[first - 1];
                let curr = str_chars[first];
                let is_sep = neighbor == '_' || neighbor == ' ';
                if is_sep || (neighbor.is_lowercase() && curr.is_uppercase()) {
                    score += 12 + 25;
                    in_sep_seq = true;
                } else {
                    non_begin_seq_bonus += 4;
                }
            }
        }

        for i in 1..next_match {
            let cur = matches[i] as usize;
            let prev_m = matches[i - 1] as usize;
            if cur == prev_m + 1 {
                if i == cur {
                    score += 20;
                } else if in_sep_seq {
                    score += 17;
                } else {
                    score += non_begin_seq_bonus;
                    non_begin_seq_bonus += 4;
                }
            } else {
                all_consecutive = false;
                score += -((cur - prev_m) as i32) - 2;
                in_sep_seq = false;
                non_begin_seq_bonus = 10;
            }
            if cur > 0 {
                let neighbor = str_chars[cur - 1];
                let curr = str_chars[cur];
                let is_sep = neighbor == '_' || neighbor == ' ';
                if is_sep || (neighbor.is_lowercase() && curr.is_uppercase()) {
                    score += 25;
                    in_sep_seq = true;
                }
            }
        }
        if all_consecutive {
            score *= 2;
        }
        *out_score = score;
        *total_matches += 1;

        if recursive_match && best_recursive_score > *out_score {
            *matches = best_recursive_matches;
            *out_score = best_recursive_score;
        }
        true
    } else if recursive_match {
        *matches = best_recursive_matches;
        *out_score = best_recursive_score;
        true
    } else {
        false
    }
}

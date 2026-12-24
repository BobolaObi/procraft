//! A list of the person's (the palettes, the gradients, the canvas sizes) kept in one file by two runs of the
//! app at once, as two ProCraft windows on a computer are. Each run holds the list as it read it and writes
//! it out whole, so one written as it is there would undo what the other run changed meanwhile.

/// `ours`, a list as this run has it now, with what another run changed in its file since: `held` is what
/// this run had when it last read or wrote the file, `file` what the file holds now. What the other run
/// took out is gone, what it added comes after what it stands after there, and an entry both changed is
/// there as each has it.
pub fn merged_lists<T: Clone + PartialEq>(held: &[T], ours: &[T], file: &[T]) -> Vec<T> {
    let mut all = ours.to_vec();
    if file == held {
        return all;
    }
    for gone in beyond(held, file) {
        if let Some(at) = all.iter().position(|entry| *entry == gone) {
            all.remove(at);
        }
    }
    let mut added = beyond(file, held);
    let mut next = 0;
    for entry in file {
        if let Some(at) = added.iter().position(|a| a == entry) {
            all.insert(next.min(all.len()), added.remove(at));
            next += 1;
        } else if let Some(at) = all.iter().position(|a| a == entry) {
            next = at + 1;
        }
    }
    all
}

/// The entries of `list` that aren't in `other`, one there twice and in `other` once being left once.
fn beyond<T: Clone + PartialEq>(list: &[T], other: &[T]) -> Vec<T> {
    let mut other: Vec<&T> = other.iter().collect();
    let left = list.iter().filter(|entry| match other.iter().position(|o| o == entry) {
        Some(at) => {
            other.swap_remove(at);
            false
        }
        None => true,
    });
    left.cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `held` changed to `ours` here and to `file` by another run, as letters.
    fn merged(held: &str, ours: &str, file: &str) -> String {
        let letters = |s: &str| s.chars().collect::<Vec<_>>();
        merged_lists(&letters(held), &letters(ours), &letters(file)).into_iter().collect()
    }

    #[test]
    fn what_two_runs_change_in_a_list_is_all_kept() {
        // only here (moved, taken out, added), and only there
        for ours in ["abc", "cab", "ac", "axbc", ""] {
            assert_eq!(merged("abc", ours, "abc"), ours);
            assert_eq!(merged("abc", "abc", ours).len(), ours.len(), "{ours}");
        }
        // added in both, each where it was put
        assert_eq!(merged("abc", "abcx", "yabc"), "yabcx");
        assert_eq!(merged("abc", "xabc", "abyc"), "xabyc");
        // taken out in both, and changed (`b` to `B`) there with another taken out here
        assert_eq!(merged("abc", "bc", "ab"), "b");
        assert_eq!(merged("abc", "bc", "aBc"), "Bc");
        // changed in both: as each has it
        assert_eq!(merged("abc", "aXc", "aBc"), "aBXc");
        // one twice in the list, one of them taken out there
        assert_eq!(merged("aab", "aabx", "ab"), "abx");
        // the next change here, the file holding what the other run added already
        assert_eq!(merged("abcx", "abcxz", "yabcx"), "yabcxz");
        assert_eq!(merged("abcx", "bcx", "yabcx"), "ybcx");
    }
}

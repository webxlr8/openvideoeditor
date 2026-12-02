//! Optimal one-to-one assignment (the Hungarian method, design D2): rows to columns so that the summed score is
//! largest. Used to match each file's clusters to the project's speakers, and to score the diarization error rate
//! with the best mapping of found speakers to reference speakers.

/// For each row, the column it gets (or `None` when there are more rows than columns), maximising the summed
/// `score[row][col]`. Rows of unequal length count missing entries as 0. O(n³).
pub fn maximize(score: &[Vec<f64>]) -> Vec<Option<usize>> {
    let rows = score.len();
    let cols = score.iter().map(Vec::len).max().unwrap_or(0);
    if rows == 0 || cols == 0 {
        return vec![None; rows];
    }
    let n = rows.max(cols);
    let big = score.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs())) + 1.0;
    // Minimise cost = big - score over a square matrix padded with `big` (score 0).
    let cost = |i: usize, j: usize| -> f64 { big - score.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0.0) };
    // Jonker-Volgenant style shortest augmenting path, 1-based with a virtual row and column 0.
    let inf = f64::INFINITY;
    let mut u = vec![0.0; n + 1];
    let mut v = vec![0.0; n + 1];
    let mut p = vec![0usize; n + 1];
    let mut way = vec![0usize; n + 1];
    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0;
        let mut minv = vec![inf; n + 1];
        let mut used = vec![false; n + 1];
        loop {
            used[j0] = true;
            let i0 = p[j0];
            let mut delta = inf;
            let mut j1 = 0;
            for j in 1..=n {
                if !used[j] {
                    let cur = cost(i0 - 1, j - 1) - u[i0] - v[j];
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            for j in 0..=n {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }
    let mut out = vec![None; rows];
    for (j, &i) in p.iter().enumerate().skip(1) {
        if i >= 1 && i <= rows && j <= cols {
            out[i - 1] = Some(j - 1);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brute(score: &[Vec<f64>]) -> f64 {
        fn go(score: &[Vec<f64>], row: usize, used: &mut Vec<bool>) -> f64 {
            if row == score.len() {
                return 0.0;
            }
            let mut best = go(score, row + 1, used); // row unassigned
            for j in 0..used.len() {
                if !used[j] {
                    used[j] = true;
                    best = best.max(score[row][j] + go(score, row + 1, used));
                    used[j] = false;
                }
            }
            best
        }
        let cols = score.first().map_or(0, Vec::len);
        go(score, 0, &mut vec![false; cols])
    }

    fn total(score: &[Vec<f64>], a: &[Option<usize>]) -> f64 {
        a.iter().enumerate().filter_map(|(i, j)| j.map(|j| score[i][j])).sum()
    }

    #[test]
    fn greedy_would_lose_here() {
        // Greedy takes 0.9 (row 0 → col 0) and leaves row 1 with 0.1; the optimum is 0.8 + 0.8.
        let s = vec![vec![0.9, 0.8], vec![0.8, 0.1]];
        assert_eq!(maximize(&s), vec![Some(1), Some(0)]);
    }

    #[test]
    fn matches_brute_force_on_rectangles() {
        let mut seed = 7u64;
        let mut r = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % 1000) as f64 / 1000.0 - 0.3
        };
        for (rows, cols) in [(1, 1), (2, 3), (3, 2), (4, 4), (5, 3), (3, 5)] {
            for _ in 0..20 {
                let s: Vec<Vec<f64>> = (0..rows).map(|_| (0..cols).map(|_| r()).collect()).collect();
                let a = maximize(&s);
                let mut cols_used: Vec<usize> = a.iter().flatten().copied().collect();
                cols_used.sort();
                cols_used.dedup();
                assert_eq!(cols_used.len(), a.iter().flatten().count(), "one-to-one");
                assert_eq!(a.iter().flatten().count(), rows.min(cols));
                // Negative scores may be better left out; brute force may leave rows out, the assignment never
                // does, so compare only when every score is non-negative.
                if s.iter().flatten().all(|x| *x >= 0.0) {
                    assert!((total(&s, &a) - brute(&s)).abs() < 1e-9);
                }
            }
        }
        assert!(maximize(&[]).is_empty());
    }
}

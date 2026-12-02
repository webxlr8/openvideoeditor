//! Agglomerative clustering of speaker embeddings with average linkage on cosine similarity (design D1): clusters
//! merge, most similar pair first, until no pair is more similar than the threshold. The nearest-neighbour chain
//! keeps it at O(n²) time; past [`MAX_POINTS`] windows an even sample is clustered and the rest join the most similar
//! cluster centroid.

/// Most windows clustered directly (memory: n² / 2 similarities).
pub const MAX_POINTS: usize = 1500;

/// Unit-length copy of `v` (zero vectors stay zero).
pub fn normalized(v: &[f32]) -> Vec<f32> {
    let n = v.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>().sqrt();
    if n == 0.0 { v.to_vec() } else { v.iter().map(|x| (*x as f64 / n) as f32).collect() }
}

/// Dot product (the cosine of unit vectors).
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (*x as f64) * (*y as f64)).sum::<f64>() as f32
}

/// The unit-length mean direction of `points` (unit vectors) chosen by `members`.
pub fn centroid(points: &[Vec<f32>], members: impl Iterator<Item = usize>) -> Vec<f32> {
    let dim = points.first().map_or(0, Vec::len);
    let mut sum = vec![0.0f64; dim];
    for i in members {
        for (s, x) in sum.iter_mut().zip(&points[i]) {
            *s += *x as f64;
        }
    }
    normalized(&sum.iter().map(|x| *x as f32).collect::<Vec<_>>())
}

/// Lower-triangle similarity matrix.
struct Sim {
    v: Vec<f32>,
}

impl Sim {
    fn idx(i: usize, j: usize) -> usize {
        let (a, b) = if i > j { (i, j) } else { (j, i) };
        a * (a - 1) / 2 + b
    }
    fn get(&self, i: usize, j: usize) -> f32 {
        self.v[Sim::idx(i, j)]
    }
    fn set(&mut self, i: usize, j: usize, x: f32) {
        self.v[Sim::idx(i, j)] = x;
    }
}

/// Cluster labels `0..k` for unit vectors `points`, numbered by first appearance. Deterministic: ties go to the lower
/// index.
pub fn cluster(points: &[Vec<f32>], threshold: f32) -> Vec<usize> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    if n > MAX_POINTS {
        let sample: Vec<usize> = (0..MAX_POINTS).map(|k| k * n / MAX_POINTS).collect();
        let sub: Vec<Vec<f32>> = sample.iter().map(|&i| points[i].clone()).collect();
        let labels = cluster(&sub, threshold);
        let k = labels.iter().max().map_or(0, |m| m + 1);
        let cents: Vec<Vec<f32>> = (0..k)
            .map(|c| centroid(&sub, labels.iter().enumerate().filter(|(_, l)| **l == c).map(|(i, _)| i)))
            .collect();
        let raw: Vec<usize> = points
            .iter()
            .map(|p| {
                let mut best = (0, f32::MIN);
                for (c, m) in cents.iter().enumerate() {
                    let s = dot(p, m);
                    if s > best.1 {
                        best = (c, s);
                    }
                }
                best.0
            })
            .collect();
        return renumber(&raw);
    }
    let mut sim = Sim { v: vec![0.0; n * (n - 1) / 2] };
    for i in 1..n {
        for j in 0..i {
            sim.set(i, j, dot(&points[i], &points[j]));
        }
    }
    let mut size = vec![1usize; n];
    let mut active = vec![true; n];
    // Which original points each active cluster holds, through a parent link.
    let mut parent: Vec<usize> = (0..n).collect();
    let mut chain: Vec<usize> = Vec::new();
    let mut remaining = n;
    while remaining > 1 {
        if chain.is_empty() {
            chain.push(active.iter().position(|a| *a).unwrap_or(0));
        }
        let top = chain[chain.len() - 1];
        let prev = (chain.len() >= 2).then(|| chain[chain.len() - 2]);
        let mut best: Option<(usize, f32)> = None;
        for (j, _) in active.iter().enumerate().filter(|(j, a)| **a && *j != top) {
            let s = sim.get(top, j);
            // Prefer the previous chain element on ties, so the chain stops.
            let better = match best {
                None => true,
                Some((b, bs)) => s > bs || (s == bs && Some(j) == prev && Some(b) != prev),
            };
            if better {
                best = Some((j, s));
            }
        }
        let Some((nn, s)) = best else { break };
        if Some(nn) == prev {
            chain.pop();
            chain.pop();
            let (keep, gone) = if top < nn { (top, nn) } else { (nn, top) };
            for (j, _) in active.iter().enumerate().filter(|(j, a)| **a && *j != keep && *j != gone) {
                {
                    let merged = (sim.get(keep, j) * size[keep] as f32 + sim.get(gone, j) * size[gone] as f32)
                        / (size[keep] + size[gone]) as f32;
                    sim.set(keep, j, merged);
                }
            }
            size[keep] += size[gone];
            active[gone] = false;
            // The full tree is built; only merges at or above the threshold join clusters. Average linkage is
            // reducible, so every merge above one below the threshold is below it too: this is the tree cut.
            if s >= threshold {
                parent[gone] = keep;
            }
            remaining -= 1;
        } else {
            chain.push(nn);
        }
    }
    let root = |mut i: usize| {
        while parent[i] != i {
            i = parent[i];
        }
        i
    };
    let raw: Vec<usize> = (0..n).map(root).collect();
    renumber(&raw)
}

/// Labels numbered `0..k` by first appearance.
pub fn renumber(raw: &[usize]) -> Vec<usize> {
    let mut seen: Vec<usize> = Vec::new();
    raw.iter()
        .map(|r| match seen.iter().position(|s| s == r) {
            Some(p) => p,
            None => {
                seen.push(*r);
                seen.len() - 1
            }
        })
        .collect()
}

/// Moves the members of clusters holding fewer than `min_size` points to the most similar large cluster (by
/// centroid), and numbers the result again. When no cluster is large enough, the labels stay as they are.
pub fn absorb_small(points: &[Vec<f32>], labels: &[usize], min_size: usize) -> Vec<usize> {
    let k = labels.iter().max().map_or(0, |m| m + 1);
    let sizes: Vec<usize> = (0..k).map(|c| labels.iter().filter(|l| **l == c).count()).collect();
    let big: Vec<usize> = (0..k).filter(|c| sizes[*c] >= min_size).collect();
    if big.is_empty() || big.len() == k {
        return labels.to_vec();
    }
    let cents: Vec<Vec<f32>> = big
        .iter()
        .map(|&c| centroid(points, labels.iter().enumerate().filter(|(_, l)| **l == c).map(|(i, _)| i)))
        .collect();
    let raw: Vec<usize> = labels
        .iter()
        .enumerate()
        .map(|(i, &l)| {
            if sizes[l] >= min_size {
                return l;
            }
            let mut best = (big[0], f32::MIN);
            for (b, m) in big.iter().zip(&cents) {
                let s = dot(&points[i], m);
                if s > best.1 {
                    best = (*b, s);
                }
            }
            best.0
        })
        .collect();
    renumber(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unit vector along axis `a`, nudged by `e` along axis `b`.
    fn p(a: usize, b: usize, e: f32) -> Vec<f32> {
        let mut v = vec![0.0; 8];
        v[a] = 1.0;
        v[b] += e;
        normalized(&v)
    }

    #[test]
    fn separates_two_groups_and_keeps_order() {
        let pts = vec![p(0, 1, 0.1), p(2, 3, 0.1), p(0, 1, 0.2), p(2, 3, 0.3), p(0, 4, 0.1)];
        assert_eq!(cluster(&pts, 0.5), vec![0, 1, 0, 1, 0]);
        // A threshold above every pair keeps each point alone; a very low one merges everything.
        assert_eq!(cluster(&pts, 0.9999), vec![0, 1, 2, 3, 4]);
        assert_eq!(cluster(&pts, -1.0), vec![0; 5]);
        assert!(cluster(&[], 0.5).is_empty());
    }

    #[test]
    fn many_points_are_sampled_then_assigned() {
        let pts: Vec<Vec<f32>> =
            (0..MAX_POINTS + 301).map(|i| if i % 3 == 0 { p(5, 6, 0.05) } else { p(1, 2, 0.05) }).collect();
        let l = cluster(&pts, 0.5);
        assert_eq!(l.len(), pts.len());
        assert!(l.iter().enumerate().all(|(i, x)| *x == if i % 3 == 0 { 0 } else { 1 }));
    }

    #[test]
    fn small_clusters_join_the_nearest_large_one() {
        let pts = vec![p(0, 1, 0.1), p(0, 1, 0.2), p(2, 3, 0.1), p(2, 3, 0.2), p(0, 5, 0.9)];
        let labels = vec![0, 0, 1, 1, 2];
        assert_eq!(absorb_small(&pts, &labels, 2), vec![0, 0, 1, 1, 0]);
        assert_eq!(absorb_small(&pts, &labels, 3), labels);
    }
}

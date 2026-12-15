//! Ressort amorti : la forme de l'encoche s'étire et se rétracte avec un léger rebond, comme une île dynamique.

#[derive(Clone, Copy, Debug)]
pub struct Spring { pub value: f32, pub velocity: f32, pub target: f32 }

/// Raideur et amortissement : rebond court (≈ 5 % de dépassement), stabilisé en ~0,35 s.
const K: f32 = 320.0;
const C: f32 = 2.0 * 0.72 * 17.9; // ζ = 0,72 pour √K ≈ 17,9

impl Spring {
    pub fn new(v: f32) -> Self { Self { value: v, velocity: 0.0, target: v } }
    /// Avance de `dt` secondes (sous-pas pour rester stable si une image tarde). Renvoie vrai tant que ça bouge.
    pub fn step(&mut self, dt: f32) -> bool {
        let mut left = dt.min(0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let a = K * (self.target - self.value) - C * self.velocity;
            self.velocity += a * h;
            self.value += self.velocity * h;
            left -= h;
        }
        if (self.target - self.value).abs() < 0.3 && self.velocity.abs() < 2.0 { self.value = self.target; self.velocity = 0.0; return false; }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converge_avec_un_petit_rebond() {
        let mut s = Spring::new(100.0);
        s.target = 400.0;
        let (mut max, mut t) = (0f32, 0f32);
        while s.step(1.0 / 60.0) { max = max.max(s.value); t += 1.0 / 60.0; assert!(t < 2.0); }
        assert_eq!(s.value, 400.0);
        assert!(max > 400.0 && max < 430.0, "dépassement {max}");
        assert!(t < 0.8, "durée {t}");
    }
}

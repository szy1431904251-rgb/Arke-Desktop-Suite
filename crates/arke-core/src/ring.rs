/// Zero-allocation fixed-capacity ring buffer for real-time telemetry waveforms.
#[derive(Debug, Clone)]
pub struct RingBuffer<T: Copy + Default, const N: usize> {
    data: [T; N],
    head: usize,
    len: usize,
}

impl<T: Copy + Default, const N: usize> Default for RingBuffer<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + Default, const N: usize> RingBuffer<T, N> {
    pub fn new() -> Self {
        Self {
            data: [T::default(); N],
            head: 0,
            len: 0,
        }
    }

    pub const fn capacity(&self) -> usize {
        N
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    pub fn push(&mut self, value: T) {
        if N == 0 {
            return;
        }
        self.data[self.head] = value;
        self.head = (self.head + 1) % N;
        if self.len < N {
            self.len += 1;
        }
    }

    pub fn latest(&self) -> Option<T> {
        if self.len == 0 || N == 0 {
            return None;
        }
        let idx = (self.head + N - 1) % N;
        Some(self.data[idx])
    }

    /// Iterates oldest -> newest.
    pub fn iter_ordered(&self) -> impl Iterator<Item = T> + '_ {
        let start = if self.len < N { 0 } else { self.head };
        (0..self.len).map(move |i| self.data[(start + i) % N])
    }

    /// Copies ordered samples (oldest -> newest) into caller-provided buffer.
    pub fn copy_into(&self, out: &mut [T]) -> usize {
        let count = self.len.min(out.len());
        let skip = self.len - count;
        let start = if self.len < N { 0 } else { self.head };
        for i in 0..count {
            out[i] = self.data[(start + skip + i) % N];
        }
        count
    }

    /// Fills `out` right-aligned with older empty slots zero-filled.
    pub fn fill_aligned(&self, out: &mut [T]) {
        let cap = out.len();
        if self.len >= cap {
            self.copy_into(out);
            return;
        }
        let pad = cap - self.len;
        for slot in &mut out[..pad] {
            *slot = T::default();
        }
        self.copy_into(&mut out[pad..]);
    }
}

impl<const N: usize> RingBuffer<f32, N> {
    pub fn max_val(&self, min_floor: f32) -> f32 {
        let mut m = min_floor;
        for v in self.iter_ordered() {
            if v.is_finite() && v > m {
                m = v;
            }
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_ordering_and_wrap() {
        let mut rb: RingBuffer<f32, 4> = RingBuffer::new();
        assert!(rb.is_empty());
        assert_eq!(rb.latest(), None);

        rb.push(1.0);
        rb.push(2.0);
        rb.push(3.0);
        let ordered: Vec<_> = rb.iter_ordered().collect();
        assert_eq!(ordered, vec![1.0, 2.0, 3.0]);
        assert_eq!(rb.latest(), Some(3.0));

        rb.push(4.0);
        rb.push(5.0);
        rb.push(6.0);
        let ordered: Vec<_> = rb.iter_ordered().collect();
        assert_eq!(ordered, vec![3.0, 4.0, 5.0, 6.0]);
        assert_eq!(rb.len(), 4);
        assert_eq!(rb.max_val(1.0), 6.0);

        let mut aligned = [9.0; 6];
        rb.fill_aligned(&mut aligned);
        assert_eq!(aligned, [0.0, 0.0, 3.0, 4.0, 5.0, 6.0]);

        rb.clear();
        assert!(rb.is_empty());
    }
}

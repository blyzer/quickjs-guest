//! Deterministic resource accounting.
//!
//! Fuel and memory are *computed*, never measured: the same program on any
//! platform spends the same fuel and the same bytes. Nothing here reads a clock,
//! `size_of`, or the allocator, so wasm32 and x86-64 agree.

/// Fuel charged for an allocation of `bytes`: one unit plus one per 64 bytes.
pub const ALLOC_FUEL_SHIFT: u32 = 6;
/// Fuel charged for copying or scanning `n` units of text or properties.
pub const COPY_FUEL_SHIFT: u32 = 4;

/// Why execution stopped before producing a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trap {
    OutOfFuel,
    OutOfMemory,
    /// Source nesting or call depth beyond the configured counter.
    TooDeep,
    StringTooLong,
}

impl Trap {
    pub fn name(self) -> &'static str {
        match self {
            Trap::OutOfFuel => "OutOfFuel",
            Trap::OutOfMemory => "OutOfMemory",
            Trap::TooDeep => "TooDeep",
            Trap::StringTooLong => "StringTooLong",
        }
    }
}

/// Fuel and heap limits plus the counters that enforce them.
#[derive(Clone, Debug)]
pub struct Budget {
    fuel_limit: u64,
    fuel_used: u64,
    mem_limit: u64,
    mem_used: u64,
    /// Bytes held outside the heap (source text, compiled code). They count
    /// against the limit and the peak, but not against `mem_used`, which the
    /// heap's own accounting must equal.
    ext_used: u64,
    mem_peak: u64,
}

impl Budget {
    pub fn new(fuel_limit: u64, mem_limit: u64) -> Budget {
        Budget {
            fuel_limit,
            fuel_used: 0,
            mem_limit,
            mem_used: 0,
            ext_used: 0,
            mem_peak: 0,
        }
    }

    pub fn unlimited() -> Budget {
        Budget::new(u64::MAX, u64::MAX)
    }

    /// Spend `n` fuel. The counter keeps counting past the limit so the caller
    /// can report how far it got, but every later charge fails too.
    #[inline]
    pub fn charge(&mut self, n: u64) -> Result<(), Trap> {
        self.fuel_used = self.fuel_used.saturating_add(n);
        if self.fuel_used > self.fuel_limit {
            Err(Trap::OutOfFuel)
        } else {
            Ok(())
        }
    }

    /// Spend one fuel: the dispatch loop's charge for every instruction. The counter cannot
    /// overflow in any run that could finish (2^64 instructions), so it adds without the
    /// saturation `charge` needs for the large charges.
    #[inline(always)]
    pub fn charge_one(&mut self) -> Result<(), Trap> {
        self.fuel_used = self.fuel_used.wrapping_add(1);
        if self.fuel_used > self.fuel_limit {
            Err(Trap::OutOfFuel)
        } else {
            Ok(())
        }
    }

    /// Fuel for allocating `bytes`.
    #[inline]
    pub fn alloc_fuel(bytes: u64) -> u64 {
        1 + (bytes >> ALLOC_FUEL_SHIFT)
    }

    /// Fuel for copying or scanning `units` items.
    #[inline]
    pub fn copy_fuel(units: u64) -> u64 {
        units >> COPY_FUEL_SHIFT
    }

    /// Account `bytes` of new heap. Fails without changing anything when the
    /// limit would be crossed.
    #[inline]
    pub fn reserve(&mut self, bytes: u64) -> Result<(), Trap> {
        let next = self.mem_used.saturating_add(bytes);
        let total = next.saturating_add(self.ext_used);
        if total > self.mem_limit {
            return Err(Trap::OutOfMemory);
        }
        self.mem_used = next;
        if total > self.mem_peak {
            self.mem_peak = total;
        }
        Ok(())
    }

    /// Whether `bytes` more would fit, without accounting for them. Used before building a
    /// large temporary in Rust memory, so a too-large request fails before it allocates.
    #[inline]
    pub fn check_fits(&self, bytes: u64) -> Result<(), Trap> {
        let total = self.mem_used.saturating_add(self.ext_used).saturating_add(bytes);
        if total > self.mem_limit {
            Err(Trap::OutOfMemory)
        } else {
            Ok(())
        }
    }

    /// Account for `bytes` kept outside the heap for the life of the machine.
    pub fn reserve_external(&mut self, bytes: u64) -> Result<(), Trap> {
        let total = self.mem_used.saturating_add(self.ext_used).saturating_add(bytes);
        if total > self.mem_limit {
            return Err(Trap::OutOfMemory);
        }
        self.ext_used += bytes;
        if total > self.mem_peak {
            self.mem_peak = total;
        }
        Ok(())
    }

    pub fn ext_used(&self) -> u64 {
        self.ext_used
    }

    /// Account `bytes` that were allocated before limits applied (the realm's
    /// own base objects). Never fails.
    pub(crate) fn force_reserve(&mut self, bytes: u64) {
        self.mem_used = self.mem_used.saturating_add(bytes);
        if self.mem_used > self.mem_peak {
            self.mem_peak = self.mem_used;
        }
    }

    #[inline]
    pub fn release(&mut self, bytes: u64) {
        self.mem_used = self.mem_used.saturating_sub(bytes);
    }

    pub fn fuel_used(&self) -> u64 {
        self.fuel_used
    }
    pub fn fuel_limit(&self) -> u64 {
        self.fuel_limit
    }
    pub fn mem_used(&self) -> u64 {
        self.mem_used
    }
    pub fn mem_limit(&self) -> u64 {
        self.mem_limit
    }
    pub fn mem_peak(&self) -> u64 {
        self.mem_peak
    }
}

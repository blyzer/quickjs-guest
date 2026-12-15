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

/// Instructions the interpreter pays for at once. See [`Budget::step`].
const PREPAY: u64 = 256;

/// Fuel and heap limits plus the counters that enforce them.
///
/// Fuel for the interpreter's instructions is paid in advance, a chunk at a time, so an
/// instruction costs one decrement instead of a limit check. This changes nothing a caller can
/// see: [`fuel_used`](Budget::fuel_used) is the fuel of the instructions that have run, a chunk is
/// only paid in advance when all of it fits under the limit, and a charge that would cross the
/// limit first takes back the part of a chunk not yet run and then decides, so every trap lands
/// on the same instruction, with the same count, as charging each instruction one by one.
#[derive(Clone, Debug)]
pub struct Budget {
    fuel_limit: u64,
    /// Fuel charged, *including* `prepaid`: the fuel of the instructions that have run plus the
    /// part of the current chunk that has not.
    fuel_used: u64,
    /// Instructions paid for and not yet run.
    prepaid: u64,
    /// Live heap bytes at which the collector should run; see [`Budget::set_gc_soft`].
    gc_soft: u64,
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
            prepaid: 0,
            gc_soft: u64::MAX,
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
            return self.charge_over();
        }
        Ok(())
    }

    /// The charged total, prepaid instructions included, is past the limit. Take back the
    /// instructions not yet run and decide on the fuel that has actually been spent.
    #[cold]
    #[inline(never)]
    fn charge_over(&mut self) -> Result<(), Trap> {
        self.fuel_used = self.fuel_used.saturating_sub(self.prepaid);
        self.prepaid = 0;
        if self.fuel_used > self.fuel_limit {
            Err(Trap::OutOfFuel)
        } else {
            Ok(())
        }
    }

    /// Pay for one interpreter instruction. `Ok(true)` means the caller must now ask whether the
    /// collector should run (live heap at or over the soft limit); `Ok(false)` means it need not,
    /// because no allocation has pushed the heap over the limit since the last check.
    #[inline(always)]
    pub fn step(&mut self) -> Result<bool, Trap> {
        if self.prepaid != 0 {
            self.prepaid -= 1;
            return Ok(false);
        }
        self.step_slow()
    }

    #[cold]
    #[inline(never)]
    fn step_slow(&mut self) -> Result<bool, Trap> {
        // Nothing is prepaid, so the charged total is the fuel spent.
        let pressure = self.mem_used >= self.gc_soft;
        if !pressure && self.fuel_used.saturating_add(PREPAY) <= self.fuel_limit {
            self.fuel_used += PREPAY;
            self.prepaid = PREPAY - 1;
            return Ok(false);
        }
        self.fuel_used = self.fuel_used.saturating_add(1);
        if self.fuel_used > self.fuel_limit {
            return Err(Trap::OutOfFuel);
        }
        Ok(pressure)
    }

    /// Set the live heap size at which [`Heap::should_collect`](crate::heap::Heap::should_collect)
    /// turns true.
    pub fn set_gc_soft(&mut self, bytes: u64) {
        self.gc_soft = bytes;
        if self.mem_used >= bytes {
            self.drop_prepay();
        }
    }

    pub fn gc_soft(&self) -> u64 {
        self.gc_soft
    }

    /// Stop paying in advance: the next instruction takes the slow path, which checks the
    /// collector first. Called when the heap crosses the soft limit.
    #[inline]
    fn drop_prepay(&mut self) {
        self.fuel_used = self.fuel_used.saturating_sub(self.prepaid);
        self.prepaid = 0;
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
        if next >= self.gc_soft {
            self.drop_prepay();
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
        if self.mem_used >= self.gc_soft {
            self.drop_prepay();
        }
    }

    #[inline]
    pub fn release(&mut self, bytes: u64) {
        self.mem_used = self.mem_used.saturating_sub(bytes);
    }

    /// Fuel spent so far: that of every instruction run and every charge made.
    pub fn fuel_used(&self) -> u64 {
        self.fuel_used.saturating_sub(self.prepaid)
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

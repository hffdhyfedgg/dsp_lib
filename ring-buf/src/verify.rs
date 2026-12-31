//! Модуль верификации кольцевого буфера.
//! Существует только при запуске через cargo verus (cfg(verus_only)).

// !!!!
// ВАЖНО: мы отказались от verus сейчас -- это не используемый код. Я его оставляю на будущее, когда мы снова вернёмся к формальной верификации кода!
// !!!!

use crate::cbuf2n::CBuf2N;
use crate::traits::CircularBuffer;
use vstd::arithmetic::power2::pow2;
use vstd::map::Map;
use vstd::prelude::*;
use vstd::raw_ptr::{MemContents, PointsTo};
use vstd::set::Set;

verus! {

// =============================================================================
// Математические определения
// =============================================================================

pub open spec fn is_power_of_two(n: int) -> bool {
    n > 0 && exists |k: nat| n == pow2(k)
}

pub open spec fn phys_index_math(head: int, mask: int, index: int) -> int {
    let size = mask + 1;
    (head - index).spec_euclidean_mod(size)
}

// =============================================================================
// Инвариант
// =============================================================================

pub open spec fn cbuf2n_inv<T>(buf: &CBuf2N<T>) -> bool {
    let size = buf.mask() as int + 1;
    &&& buf.mask() < usize::MAX
    &&& is_power_of_two(size)
    &&& buf.head() <= buf.mask()
    &&& buf.mem.dom() == Set::new(|i: usize| (i as int) < size)
    &&& forall |i: usize| (i as int) < size ==> {
        &&& buf.mem[i].ptr() == buf.as_ptr_mut_spec().add(i)
        &&& buf.mem[i].is_init()
    }
}

// =============================================================================
// Леммы
// =============================================================================

pub proof fn lemma_phys_index_in_bounds<T>(buf: &CBuf2N<T>, index: isize)
    requires
        cbuf2n_inv(buf),
    ensures
        0 <= phys_index_math(buf.head() as int, buf.mask() as int, index as int)
            < (buf.mask() as int + 1),
{
    let size = buf.mask() as int + 1;
    assert(is_power_of_two(size));
    assert(0 <= (buf.head() as int - index as int).spec_euclidean_mod(size) < size);
}

pub proof fn lemma_token_exists<T>(buf: &CBuf2N<T>, phys: usize)
    requires
        cbuf2n_inv(buf),
        0 <= phys < buf.size(),
    ensures
        buf.mem.dom().contains(phys),
{
    let size = buf.mask() as int + 1;
    assert(buf.mem.dom() == Set::new(|i: usize| (i as int) < size));
    assert(0 <= (phys as int) < size);
}

// =============================================================================
// Верифицированная обёртка (для тестов и демонстрации)
// =============================================================================

pub struct VerifiedCBuf2N<T> {
    pub inner: CBuf2N<T>,
    pub ghost seq: Seq<T>,
}

impl<T> VerifiedCBuf2N<T> {
    pub open spec fn inv(&self) -> bool {
        &&& cbuf2n_inv(&self.inner)
        &&& self.seq.len() == self.inner.size() as int
    }

    pub fn get_verified(&self, index: isize) -> (result: &T)
        requires
            self.inv(),
        ensures
            true,
    {
        proof {
            lemma_phys_index_in_bounds(&self.inner, index);
        }
        self.inner.get(index)
    }

    pub fn push_verified(&mut self, item: T)
        requires
            old(self).inv(),
        ensures
            (*final(self)).inv(),
            (*final(self)).seq == old(self).seq.push(item).drop_first(),
    {
        proof {
            lemma_phys_index_in_bounds(&self.inner, -1isize);
        }
        self.inner.push(item);
        proof {
            (*final(self)).seq = old(self).seq.push(item).drop_first();
        }
    }
}

} // verus!

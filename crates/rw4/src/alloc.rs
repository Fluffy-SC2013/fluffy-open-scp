//! 可失败的预分配：解码输出可能比输入字节膨胀（如 2 字节索引 → 12 字节三角形），
//! 32 位目标上 `Vec::with_capacity` / `vec!` 超过 `isize::MAX` 字节会 panic，
//! 分配失败会直接 abort。此处统一改为返回 `Error::Overflow`。

use crate::error::{Error, Result};

/// `cap` 个 `T` 的字节数；超出 `usize` 或 `isize::MAX`（`Layout` 上限）时为 `None`。
pub(crate) fn layout_bytes<T>(cap: usize) -> Option<usize> {
    cap.checked_mul(size_of::<T>())
        .filter(|&bytes| bytes <= isize::MAX as usize)
}

/// 预留恰好 `cap` 个元素的空 `Vec`；布局越界或分配失败返回 `Error::Overflow`。
pub(crate) fn try_vec_with_capacity<T>(cap: usize, check: &'static str) -> Result<Vec<T>> {
    if layout_bytes::<T>(cap).is_none() {
        return Err(Error::Overflow { check });
    }
    let mut v = Vec::new();
    v.try_reserve_exact(cap)
        .map_err(|_| Error::Overflow { check })?;
    Ok(v)
}

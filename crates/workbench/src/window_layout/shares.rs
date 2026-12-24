//! Shares of one split: integers that sum to [`SHARE_TOTAL`].

use super::SHARE_TOTAL;

/// Round the shares once to integers that sum to [`SHARE_TOTAL`] by the largest remainder (a tie goes to the
/// earlier child); all zero gives equal shares. Applying it again changes nothing.
pub(super) fn round(shares: &mut [u32]) {
    let total: u64 = shares.iter().map(|&share| u64::from(share)).sum();
    let whole = u64::from(SHARE_TOTAL);
    if total == 0 {
        let count = shares.len() as u64;
        for (index, share) in shares.iter_mut().enumerate() {
            *share = (whole / count + u64::from((index as u64) < whole % count)) as u32;
        }
        return;
    }
    let remainders: Vec<u64> = shares.iter().map(|&share| u64::from(share) * whole % total).collect();
    for share in shares.iter_mut() {
        *share = (u64::from(*share) * whole / total) as u32;
    }
    let mut left = whole - shares.iter().map(|&share| u64::from(share)).sum::<u64>();
    let mut order: Vec<usize> = (0..shares.len()).collect();
    order.sort_by_key(|&index| std::cmp::Reverse(remainders[index])); // stable: a tie keeps the earlier child first
    for index in order {
        if left == 0 {
            break;
        }
        shares[index] += 1;
        left -= 1;
    }
}

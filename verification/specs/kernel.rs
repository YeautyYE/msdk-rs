use vstd::prelude::*;

verus! {

pub struct KeyboardStateModel {
    pub modifier: u8,
    pub usages: [u8; 6],
    pub len: u8,
}

pub open spec fn kb_wf(s: KeyboardStateModel) -> bool {
    &&& s.len <= 6
    &&& forall|i: int| 0 <= i < s.len as int ==> s.usages[i] != 0u8 && s.usages[i] < 0xE0u8
    &&& forall|i: int| s.len as int <= i < 6 ==> s.usages[i] == 0u8
    &&& forall|i: int, j: int| 0 <= i < j < s.len as int ==> s.usages[i] != s.usages[j]
}

pub open spec fn kb_empty() -> KeyboardStateModel {
    KeyboardStateModel { modifier: 0u8, usages: [0u8, 0u8, 0u8, 0u8, 0u8, 0u8], len: 0u8 }
}

pub open spec fn kb_contains_spec(s: KeyboardStateModel, u: u8) -> bool {
    if 0xE0u8 <= u && u <= 0xE7u8 {
        (s.modifier & (1u8 << ((u - 0xE0u8) as u8))) != 0u8
    } else if u == 0u8 || u >= 0xE0u8 {
        false
    } else {
        exists|i: int| 0 <= i < s.len as int && s.usages[i] == u
    }
}

pub open spec fn kb_set_slot(usages: [u8; 6], idx: int, val: u8) -> [u8; 6] {
    [
        if idx == 0 { val } else { usages[0] },
        if idx == 1 { val } else { usages[1] },
        if idx == 2 { val } else { usages[2] },
        if idx == 3 { val } else { usages[3] },
        if idx == 4 { val } else { usages[4] },
        if idx == 5 { val } else { usages[5] },
    ]
}

pub open spec fn kb_add_spec(s: KeyboardStateModel, u: u8) -> KeyboardStateModel {
    if 0xE0u8 <= u && u <= 0xE7u8 {
        KeyboardStateModel {
            modifier: s.modifier | (1u8 << ((u - 0xE0u8) as u8)),
            usages: s.usages,
            len: s.len,
        }
    } else if u == 0u8 || u >= 0xE0u8 || s.len >= 6u8 || kb_contains_spec(s, u) {
        s
    } else {
        KeyboardStateModel {
            modifier: s.modifier,
            usages: kb_set_slot(s.usages, s.len as int, u),
            len: (s.len + 1) as u8,
        }
    }
}

pub open spec fn kb_remove_at_spec(usages: [u8; 6], len: int, idx: int) -> [u8; 6]
    recommends 0 <= idx < len && len <= 6
{
    [
        if 0 < idx { usages[0] } else if 0 < len - 1 { usages[1] } else { 0u8 },
        if 1 < idx { usages[1] } else if 1 < len - 1 { usages[2] } else { 0u8 },
        if 2 < idx { usages[2] } else if 2 < len - 1 { usages[3] } else { 0u8 },
        if 3 < idx { usages[3] } else if 3 < len - 1 { usages[4] } else { 0u8 },
        if 4 < idx { usages[4] } else if 4 < len - 1 { usages[5] } else { 0u8 },
        0u8,
    ]
}

pub open spec fn kb_remove_idx_spec(s: KeyboardStateModel, idx: int) -> KeyboardStateModel {
    KeyboardStateModel {
        modifier: s.modifier,
        usages: kb_remove_at_spec(s.usages, s.len as int, idx),
        len: (s.len - 1) as u8,
    }
}

pub open spec fn kb_remove_spec(s: KeyboardStateModel, u: u8) -> KeyboardStateModel {
    if 0xE0u8 <= u && u <= 0xE7u8 {
        KeyboardStateModel {
            modifier: s.modifier & !(1u8 << ((u - 0xE0u8) as u8)),
            usages: s.usages,
            len: s.len,
        }
    } else if u == 0u8 || u >= 0xE0u8 {
        s
    } else if exists|i: int| 0 <= i < s.len as int && s.usages[i] == u {
        let idx = choose|i: int| 0 <= i < s.len as int && s.usages[i] == u;
        kb_remove_idx_spec(s, idx)
    } else {
        s
    }
}

pub proof fn lemma_kb_empty_wf()
    ensures kb_wf(kb_empty())
{
}

pub proof fn lemma_kb_add_preserves_wf(s: KeyboardStateModel, u: u8)
    requires kb_wf(s)
    ensures
        kb_wf(kb_add_spec(s, u)),
        (u == 0u8 || u >= 0xE8u8) ==> kb_add_spec(s, u) == s,
        (0xE0u8 <= u && u <= 0xE7u8) ==> (
            kb_add_spec(s, u).usages == s.usages
            && kb_add_spec(s, u).len == s.len
            && kb_add_spec(s, u).modifier == (s.modifier | (1u8 << ((u - 0xE0u8) as u8)))
        ),
        (u != 0u8 && u < 0xE0u8 && s.len < 6u8 && !kb_contains_spec(s, u)) ==> (
            kb_add_spec(s, u).len == s.len + 1
            && kb_contains_spec(kb_add_spec(s, u), u)
        ),
{
    let next = kb_add_spec(s, u);
    if 0xE0u8 <= u && u <= 0xE7u8 {
        assert(kb_wf(next));
    } else if u == 0u8 || u >= 0xE0u8 || s.len >= 6u8 || kb_contains_spec(s, u) {
        assert(next == s);
    } else {
        assert forall|i: int| 0 <= i < next.len as int
            implies next.usages[i] != 0u8 && next.usages[i] < 0xE0u8 by {
            if i < s.len as int {
                assert(next.usages[i] == s.usages[i]);
            } else {
                assert(i == s.len as int && next.usages[i] == u);
            }
        }
        assert forall|i: int, j: int| 0 <= i < j < next.len as int
            implies next.usages[i] != next.usages[j] by {
            if j < s.len as int {
                assert(next.usages[i] == s.usages[i] && next.usages[j] == s.usages[j]);
            } else {
                assert(j == s.len as int && next.usages[j] == u);
                assert(s.usages[i] != u);
            }
        }
        assert(next.usages[s.len as int] == u);
    }
}

pub proof fn lemma_kb_remove_preserves_wf(s: KeyboardStateModel, u: u8)
    requires kb_wf(s)
    ensures
        kb_wf(kb_remove_spec(s, u)),
        (u == 0u8 || u >= 0xE8u8) ==> kb_remove_spec(s, u) == s,
        !kb_contains_spec(kb_remove_spec(s, u), u),
{
    let next = kb_remove_spec(s, u);
    if 0xE0u8 <= u && u <= 0xE7u8 {
        let shift: u8 = (u - 0xE0u8) as u8;
        let mod_bits: u8 = s.modifier;
        assert(shift < 8u8);
        assert(((mod_bits & !(1u8 << shift)) & (1u8 << shift)) == 0u8) by (bit_vector);
        assert(kb_wf(next));
    } else if u == 0u8 || u >= 0xE0u8 {
        assert(kb_wf(next));
    } else if exists|i: int| 0 <= i < s.len as int && s.usages[i] == u {
        let idx = choose|i: int| 0 <= i < s.len as int && s.usages[i] == u;
        let n = s.len as int;
        assert(0 <= idx < n && n <= 6);
        assert forall|i: int| 0 <= i < next.len as int
            implies next.usages[i] != 0u8 && next.usages[i] < 0xE0u8 by {
            let src = if i < idx { i } else { i + 1 };
            assert(0 <= src < n);
            assert(next.usages[i] == s.usages[src]);
        }
        assert forall|i: int| next.len as int <= i < 6
            implies next.usages[i] == 0u8 by {
            assert(next.usages[i] == 0u8);
        }
        assert forall|i: int, j: int| 0 <= i < j < next.len as int
            implies next.usages[i] != next.usages[j] by {
            let si = if i < idx { i } else { i + 1 };
            let sj = if j < idx { j } else { j + 1 };
            assert(0 <= si < sj < n);
            assert(next.usages[i] == s.usages[si] && next.usages[j] == s.usages[sj]);
        }
        assert forall|i: int| 0 <= i < next.len as int implies next.usages[i] != u by {
            let si = if i < idx { i } else { i + 1 };
            assert(si != idx && 0 <= si < n);
            assert(next.usages[i] == s.usages[si]);
            assert(s.usages[idx] == u);
            if si < idx {
                assert(s.usages[si] != s.usages[idx]);
            } else {
                assert(s.usages[idx] != s.usages[si]);
            }
        }
    } else {
        assert(kb_wf(next));
    }
}

pub open spec fn kb_apply_ops(s: KeyboardStateModel, ops: Seq<(bool, u8)>) -> KeyboardStateModel
    decreases ops.len()
{
    if ops.len() == 0 {
        s
    } else {
        let (is_add, u) = ops[0];
        let next = if is_add { kb_add_spec(s, u) } else { kb_remove_spec(s, u) };
        kb_apply_ops(next, ops.subrange(1, ops.len() as int))
    }
}

pub proof fn lemma_kb_sequence_wf(s: KeyboardStateModel, ops: Seq<(bool, u8)>)
    requires kb_wf(s)
    ensures kb_wf(kb_apply_ops(s, ops))
    decreases ops.len()
{
    if ops.len() > 0 {
        let (is_add, u) = ops[0];
        let next = if is_add { kb_add_spec(s, u) } else { kb_remove_spec(s, u) };
        if is_add {
            lemma_kb_add_preserves_wf(s, u);
        } else {
            lemma_kb_remove_preserves_wf(s, u);
        }
        lemma_kb_sequence_wf(next, ops.subrange(1, ops.len() as int));
    }
}

pub open spec fn clamp_int(v: int, lo: int, hi: int) -> int {
    if v < lo { lo } else if v > hi { hi } else { v }
}

pub open spec fn abs_int(v: int) -> int {
    if v < 0 { -v } else { v }
}

pub open spec fn clamp_delta(d: int) -> int { clamp_int(d, -32767, 32767) }
pub open spec fn seg_step(d: int) -> int { clamp_int(d, -126, 126) }

pub open spec fn segment_sum(x: int, y: int) -> (int, int)
    decreases abs_int(x) + abs_int(y)
{
    if x == 0 && y == 0 {
        (0, 0)
    } else {
        let sx = seg_step(x);
        let sy = seg_step(y);
        let (rx, ry) = segment_sum(x - sx, y - sy);
        (sx + rx, sy + ry)
    }
}

pub open spec fn segment_count(x: int, y: int) -> nat
    decreases abs_int(x) + abs_int(y)
{
    if x == 0 && y == 0 {
        0
    } else {
        let sx = seg_step(x);
        let sy = seg_step(y);
        1 + segment_count(x - sx, y - sy)
    }
}

pub proof fn lemma_segment_step_strict_decrease(x: int, y: int)
    requires !(x == 0 && y == 0)
    ensures
        -126 <= seg_step(x) <= 126,
        -126 <= seg_step(y) <= 126,
        abs_int(x - seg_step(x)) + abs_int(y - seg_step(y)) < abs_int(x) + abs_int(y),
{
}

pub proof fn lemma_segment_conservation(x: int, y: int)
    ensures segment_sum(x, y) == (x, y)
    decreases abs_int(x) + abs_int(y)
{
    if !(x == 0 && y == 0) {
        let sx = seg_step(x);
        let sy = seg_step(y);
        lemma_segment_conservation(x - sx, y - sy);
    }
}

pub open spec fn max_int(a: int, b: int) -> int {
    if a >= b { a } else { b }
}

pub proof fn lemma_segment_count_bound(x: int, y: int)
    ensures
        segment_count(x, y) as int <= (max_int(abs_int(x), abs_int(y)) + 125) / 126,
        (abs_int(x) <= 32767 && abs_int(y) <= 32767) ==> segment_count(x, y) <= 261,
    decreases abs_int(x) + abs_int(y)
{
    if !(x == 0 && y == 0) {
        let sx = seg_step(x);
        let sy = seg_step(y);
        lemma_segment_count_bound(x - sx, y - sy);
        if abs_int(x) <= 126 && abs_int(y) <= 126 {
            assert(x - sx == 0 && y - sy == 0);
            assert(segment_count(0, 0) == 0);
            assert(segment_count(x, y) == 1);
            assert(max_int(abs_int(x), abs_int(y)) >= 1);
        } else {
            assert(max_int(abs_int(x - sx), abs_int(y - sy)) == max_int(abs_int(x), abs_int(y)) - 126);
        }
    }
}

pub open spec fn abs_bias(bias_width: int) -> int
    recommends bias_width > 0
{
    let q = 0x7FFFint / bias_width;
    (q + (q % 4)) / 4
}

pub open spec fn abs_encode_spec(xy: int, axis_res: int, bias_width: int) -> int
    recommends axis_res > 0 && bias_width > 0
{
    let base = (clamp_int(xy, 0, axis_res) * 0x7FFFint) / axis_res;
    let sum = base + abs_bias(bias_width);
    if sum > 0x7FFFint { 0x7FFFint } else { sum }
}

pub open spec fn abs_coord_to_hid_spec(x: int, y: int, width: int, height: int) -> Option<(int, int)> {
    if width <= 0 || height <= 0 {
        None
    } else {
        Some((abs_encode_spec(x, width, width), abs_encode_spec(y, height, width)))
    }
}

pub proof fn lemma_abs_coord_bounds_and_width_bias(x: int, y: int, width: int, height: int)
    ensures
        (width <= 0 || height <= 0) ==> abs_coord_to_hid_spec(x, y, width, height).is_none(),
        (width > 0 && height > 0) ==> match abs_coord_to_hid_spec(x, y, width, height) {
            Some(pair) => {
                &&& 0 <= pair.0 <= 0x7FFF
                &&& 0 <= pair.1 <= 0x7FFF
                &&& abs_encode_spec(0, width, width) == abs_encode_spec(0, height, width)
            }
            None => false,
        },
{
    if width > 0 && height > 0 {
        let cx = clamp_int(x, 0, width);
        let cy = clamp_int(y, 0, height);
        assert(0 <= cx * 0x7FFF && cx * 0x7FFF <= width * 0x7FFF) by (nonlinear_arith)
            requires 0 <= cx <= width;
        assert(0 <= cy * 0x7FFF && cy * 0x7FFF <= height * 0x7FFF) by (nonlinear_arith)
            requires 0 <= cy <= height;
        assert(0 <= (cx * 0x7FFF) / width <= 0x7FFF) by (nonlinear_arith)
            requires 0 <= cx * 0x7FFF <= width * 0x7FFF && width > 0;
        assert(0 <= (cy * 0x7FFF) / height <= 0x7FFF) by (nonlinear_arith)
            requires 0 <= cy * 0x7FFF <= height * 0x7FFF && height > 0;
        let q = 0x7FFFint / width;
        assert(q >= 0 && q % 4 >= 0) by (nonlinear_arith)
            requires width > 0 && q == 0x7FFFint / width;
        assert(abs_bias(width) >= 0);
        assert(abs_encode_spec(0, width, width) == abs_encode_spec(0, height, width));
    }
}

pub proof fn lemma_abs_encode_monotonic(xy1: int, xy2: int, axis_res: int, bias_width: int)
    requires axis_res > 0 && bias_width > 0 && xy1 <= xy2
    ensures abs_encode_spec(xy1, axis_res, bias_width) <= abs_encode_spec(xy2, axis_res, bias_width)
{
    let c1 = clamp_int(xy1, 0, axis_res);
    let c2 = clamp_int(xy2, 0, axis_res);
    assert(c1 <= c2);
    assert(c1 * 0x7FFF <= c2 * 0x7FFF) by (nonlinear_arith) requires c1 <= c2;
    assert((c1 * 0x7FFF) / axis_res <= (c2 * 0x7FFF) / axis_res) by (nonlinear_arith)
        requires c1 * 0x7FFF <= c2 * 0x7FFF && axis_res > 0;
}

pub open spec fn vid_class_spec(vid: u16) -> u8 {
    ((vid & 0x0Fu16) % 3u16) as u8
}

pub open spec fn class_allowed_spec(c: u8) -> [u8; 6] {
    if c == 1u8 {
        [1u8, 4u8, 7u8, 0xAu8, 0xDu8, 0xFFu8]
    } else if c == 2u8 {
        [2u8, 5u8, 8u8, 0xBu8, 0xEu8, 0xFFu8]
    } else {
        [0u8, 3u8, 6u8, 9u8, 0xCu8, 0xFu8]
    }
}

pub open spec fn in_allowed(tbl: [u8; 6], nibble: u8) -> bool {
    exists|i: int| 0 <= i < 6 && tbl[i] != 0xFFu8 && tbl[i] == nibble
}

pub proof fn lemma_vid_class_partition_and_inverse(vid: u16, c: u8, n: u8)
    ensures
        vid_class_spec(vid) < 3u8,
        in_allowed(class_allowed_spec(vid_class_spec(vid)), (vid & 0x0Fu16) as u8),
        (c < 3u8 && n < 16u8) ==> (
            in_allowed(class_allowed_spec(c), n) <==> (n % 3u8 == c)
        ),
{
    #[verifier::truncate]
    let low: u8 = (vid & 0x0Fu16) as u8;
    assert((vid & 0x0Fu16) < 16u16) by (bit_vector);
    assert((vid & 0x0Fu16) == ((vid & 0x0Fu16) as u8) as u16) by (bit_vector);
    assert(low < 16u8 && (vid & 0x0Fu16) == low as u16);
    let vc = vid_class_spec(vid);
    assert(vc == low % 3u8);
    assert(vc < 3u8);
    let tbl = class_allowed_spec(vc);
    if low == 0u8 || low == 1u8 || low == 2u8 { assert(tbl[0] == low); }
    else if low == 3u8 || low == 4u8 || low == 5u8 { assert(tbl[1] == low); }
    else if low == 6u8 || low == 7u8 || low == 8u8 { assert(tbl[2] == low); }
    else if low == 9u8 || low == 0xAu8 || low == 0xBu8 { assert(tbl[3] == low); }
    else if low == 0xCu8 || low == 0xDu8 || low == 0xEu8 { assert(tbl[4] == low); }
    else { assert(low == 0xFu8 && vc == 0u8 && tbl[5] == 0xFu8); }

    if c < 3u8 && n < 16u8 {
        let ct = class_allowed_spec(c);
        if n % 3u8 == c {
            if n == 0u8 || n == 1u8 || n == 2u8 { assert(ct[0] == n); }
            else if n == 3u8 || n == 4u8 || n == 5u8 { assert(ct[1] == n); }
            else if n == 6u8 || n == 7u8 || n == 8u8 { assert(ct[2] == n); }
            else if n == 9u8 || n == 0xAu8 || n == 0xBu8 { assert(ct[3] == n); }
            else if n == 0xCu8 || n == 0xDu8 || n == 0xEu8 { assert(ct[4] == n); }
            else { assert(n == 0xFu8 && c == 0u8 && ct[5] == 0xFu8); }
        }
        if in_allowed(ct, n) {
            let i = choose|i: int| 0 <= i < 6 && ct[i] != 0xFFu8 && ct[i] == n;
            assert(0 <= i < 6);
            assert(n % 3u8 == c);
        }
    }
}

pub open spec fn le_lo(v: u16) -> u8 { (v & 0xFFu16) as u8 }
pub open spec fn le_hi(v: u16) -> u8 { (v >> 8u16) as u8 }
pub open spec fn from_le(lo: u8, hi: u8) -> u16 {
    (lo as u16) | ((hi as u16) << 8u16)
}

pub proof fn lemma_u16_le_roundtrip(v: u16)
    ensures from_le(le_lo(v), le_hi(v)) == v
{
    assert((((v & 0xFFu16) as u8) as u16) | ((((v >> 8u16) as u8) as u16) << 8u16) == v) by (bit_vector);
}

pub open spec fn is_mdy_supported_spec(resp: Seq<u8>) -> bool {
    resp.len() == 65 && resp[1] == 0xFFu8 && resp[4] == 0x22u8
}

pub open spec fn build_vid_pid_f21(pre: Seq<u8>, mv: u16, mp: u16) -> Seq<u8>
    recommends pre.len() == 65
{
    Seq::new(65, |i: int|
        if i == 1 { 0xFFu8 }
        else if i == 4 { 33u8 }
        else if i == 5 { 0x01u8 }
        else if i == 6 { le_lo(mv) }
        else if i == 7 { le_hi(mv) }
        else if i == 8 { le_lo(mp) }
        else if i == 9 { le_hi(mp) }
        else if 10 <= i < 37 { pre[i] }
        else { 0u8 }
    )
}

pub open spec fn build_vid_pid_f22(pre: Seq<u8>, sv: u16, sp: u16) -> Seq<u8>
    recommends pre.len() == 65
{
    Seq::new(65, |i: int|
        if i == 1 { 0xFFu8 }
        else if i == 4 { 34u8 }
        else if i == 5 { 0x01u8 }
        else if i == 6 { le_lo(sv) }
        else if i == 7 { le_hi(sv) }
        else if i == 8 { le_lo(sp) }
        else if i == 9 { le_hi(sp) }
        else if 10 <= i < 21 { pre[i + 16] }
        else if i == 21 { 0x1Cu8 }
        else if 29 <= i < 37 { 0xFEu8 }
        else if i == 38 { 0xF0u8 }
        else { 0u8 }
    )
}

pub open spec fn reassemble_post_table(f21: Seq<u8>, f22: Seq<u8>) -> Seq<u8>
    recommends f21.len() == 65 && f22.len() == 65
{
    Seq::new(65, |i: int|
        if i == 1 { 0xFFu8 }
        else if i == 4 { 0x22u8 }
        else if 5 <= i < 21 { f21[i] }
        else if 21 <= i < 37 { f22[i - 16] }
        else { 0u8 }
    )
}

pub open spec fn parse_info_table_spec(resp: Seq<u8>) -> Option<(u16, u16, u16, u16)> {
    if resp.len() == 65 && resp[1] == 0xFFu8 && resp[4] >= 21u8 {
        Some((
            from_le(resp[6], resp[7]),
            from_le(resp[8], resp[9]),
            from_le(resp[22], resp[23]),
            from_le(resp[24], resp[25]),
        ))
    } else {
        None
    }
}

pub proof fn lemma_vid_pid_table_roundtrip(pre: Seq<u8>, mv: u16, mp: u16, sv: u16, sp: u16)
    requires is_mdy_supported_spec(pre)
    ensures ({
        let f21 = build_vid_pid_f21(pre, mv, mp);
        let f22 = build_vid_pid_f22(pre, sv, sp);
        let post = reassemble_post_table(f21, f22);
        &&& f21[1] == 0xFFu8 && f21[4] == 33u8 && f21[37] == 0x00u8
        &&& f22[1] == 0xFFu8 && f22[4] == 34u8 && f22[38] == 0xF0u8
        &&& is_mdy_supported_spec(post)
        &&& parse_info_table_spec(post) == Some((mv, mp, sv, sp))
    })
{
    let f21 = build_vid_pid_f21(pre, mv, mp);
    let f22 = build_vid_pid_f22(pre, sv, sp);
    let post = reassemble_post_table(f21, f22);
    lemma_u16_le_roundtrip(mv);
    lemma_u16_le_roundtrip(mp);
    lemma_u16_le_roundtrip(sv);
    lemma_u16_le_roundtrip(sp);
    assert(post[6] == le_lo(mv) && post[7] == le_hi(mv));
    assert(post[8] == le_lo(mp) && post[9] == le_hi(mp));
    assert(post[22] == le_lo(sv) && post[23] == le_hi(sv));
    assert(post[24] == le_lo(sp) && post[25] == le_hi(sp));
}

pub open spec fn filter_nonzero(s: Seq<u8>) -> Seq<u8>
    decreases s.len()
{
    if s.len() == 0 {
        Seq::empty()
    } else {
        let rest = filter_nonzero(s.subrange(0, s.len() - 1));
        let last = s[s.len() - 1];
        if last != 0u8 { rest.push(last) } else { rest }
    }
}

pub proof fn lemma_filter_nonzero_len_and_elems(s: Seq<u8>)
    ensures
        filter_nonzero(s).len() <= s.len(),
        forall|i: int| 0 <= i < filter_nonzero(s).len() as int ==> filter_nonzero(s)[i] != 0u8,
    decreases s.len()
{
    if s.len() > 0 {
        lemma_filter_nonzero_len_and_elems(s.subrange(0, s.len() - 1));
    }
}

pub open spec fn kb_report_frame(modifier: u8, usages: Seq<u8>) -> Seq<u8>
    recommends usages.len() == 6
{
    let nz = filter_nonzero(usages);
    let n_eff = if nz.len() == 0 { 1nat } else { nz.len() };
    Seq::new(65, |i: int|
        if i == 4 { (3 + n_eff) as u8 }
        else if i == 5 { (0x80u8 | ((2 + n_eff) as u8)) }
        else if i == 6 { modifier }
        else if 8 <= i && i - 8 < nz.len() as int { nz[i - 8] }
        else { 0u8 }
    )
}

pub proof fn lemma_kb_report_invariants(modifier: u8, usages: Seq<u8>)
    requires usages.len() == 6
    ensures ({
        let nz = filter_nonzero(usages);
        let n_eff = if nz.len() == 0 { 1nat } else { nz.len() };
        let frame = kb_report_frame(modifier, usages);
        &&& 1 <= n_eff <= 6
        &&& frame[4] == (3 + n_eff) as u8
        &&& frame[5] == (0x80u8 | ((2 + n_eff) as u8))
        &&& frame[6] == modifier
        &&& frame[7] == 0u8
        &&& (nz.len() == 0 ==> n_eff == 1 && frame[8] == 0u8)
        &&& (forall|k: int| 0 <= k < nz.len() as int ==> frame[8 + k] == nz[k] && nz[k] != 0u8)
        &&& (forall|k: int| nz.len() as int <= k < 6 ==> (#[trigger] frame[8 + k]) == 0u8)
        &&& (forall|k: int| 0 <= k < 4 ==> frame[k] == 0u8)
        &&& (forall|k: int| 14 <= k < 65 ==> frame[k] == 0u8)
    })
{
    lemma_filter_nonzero_len_and_elems(usages);
    let nz = filter_nonzero(usages);
    assert(nz.len() <= 6);
}

pub fn exec_abs_bias(width: u32) -> (out: u32)
    requires 0 < width <= 0x7FFF_FFFFu32
    ensures out as int == abs_bias(width as int)
{
    let q: u32 = 0x7FFFu32 / width;
    (q + (q % 4u32)) / 4u32
}

pub fn exec_vid_class(vid: u16) -> (c: u8)
    ensures c == vid_class_spec(vid) && c < 3u8
{
    ((vid & 0x0Fu16) % 3u16) as u8
}

}

fn main() {}

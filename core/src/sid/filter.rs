//! reSID filter (filter8580new.h / filter8580new.cc in VICE 3.7.1): the
//! 6581 op-amp/VCR model and the 8580 model, with all lookup tables built
//! exactly as reSID builds them.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from reSID (C) 1998-2010 Dag Lem, and VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use super::{build_dac_table, ChipModel};
use std::sync::OnceLock;

const OPAMP_VOLTAGE_6581: [[f64; 2]; 35] = [
    [0.81, 10.31], [0.81, 10.31], [2.40, 10.31], [2.60, 10.30], [2.70, 10.29], [2.80, 10.26],
    [2.90, 10.17], [3.00, 10.04], [3.10, 9.83], [3.20, 9.58], [3.30, 9.32], [3.50, 8.69],
    [3.70, 8.00], [4.00, 6.89], [4.40, 5.21], [4.54, 4.54], [4.60, 4.19], [4.80, 3.00],
    [4.90, 2.30], [4.95, 2.03], [5.00, 1.88], [5.05, 1.77], [5.10, 1.69], [5.20, 1.58],
    [5.40, 1.44], [5.60, 1.33], [5.80, 1.26], [6.00, 1.21], [6.40, 1.12], [7.00, 1.02],
    [7.50, 0.97], [8.50, 0.89], [10.00, 0.81], [10.31, 0.81], [10.31, 0.81],
];
const OPAMP_VOLTAGE_8580: [[f64; 2]; 23] = [
    [1.30, 8.91], [1.30, 8.91], [4.76, 8.91], [4.77, 8.90], [4.78, 8.88], [4.785, 8.86],
    [4.79, 8.80], [4.795, 8.60], [4.80, 8.25], [4.805, 7.50], [4.81, 6.10], [4.815, 4.05],
    [4.82, 2.27], [4.825, 1.65], [4.83, 1.55], [4.84, 1.47], [4.85, 1.43], [4.87, 1.37],
    [4.90, 1.34], [5.00, 1.30], [5.10, 1.30], [8.91, 1.30], [8.91, 1.30],
];

fn res_gain() -> [i32; 16] {
    let rf_r1 = (1.4 * 15.3) / (1.4 + 15.3);
    let rf_r2 = (1.4 * 7.3) / (1.4 + 7.3);
    let rf_r3 = (1.4 * 4.7) / (1.4 + 4.7);
    let s = (1 << 7) as f64;
    [
        (s * (1.4 / 1.0)) as i32,
        (s * (rf_r1 / 1.0)) as i32,
        (s * (rf_r2 / 1.0)) as i32,
        (s * (rf_r3 / 1.0)) as i32,
        (s * (1.4 / 1.4)) as i32,
        (s * (rf_r1 / 1.4)) as i32,
        (s * (rf_r2 / 1.4)) as i32,
        (s * (rf_r3 / 1.4)) as i32,
        (s * (1.4 / 2.0)) as i32,
        (s * (rf_r1 / 2.0)) as i32,
        (s * (rf_r2 / 2.0)) as i32,
        (s * (rf_r3 / 2.0)) as i32,
        (s * (1.4 / 2.8)) as i32,
        (s * (rf_r1 / 2.8)) as i32,
        (s * (rf_r2 / 2.8)) as i32,
        (s * (rf_r3 / 2.8)) as i32,
    ]
}

struct FilterInit {
    opamp_voltage: &'static [[f64; 2]],
    voice_voltage_range: f64,
    voice_dc_voltage: f64,
    c: f64,
    vdd: f64,
    vth: f64,
    ut: f64,
    k: f64,
    ucox: f64,
    wl_vcr: f64,
    wl_snake: f64,
    dac_zero: f64,
    dac_scale: f64,
    dac_2r_div_r: f64,
    dac_term: bool,
}

const INIT: [FilterInit; 2] = [
    FilterInit {
        opamp_voltage: &OPAMP_VOLTAGE_6581,
        voice_voltage_range: 1.5,
        voice_dc_voltage: 5.075,
        c: 470e-12,
        vdd: 12.18,
        vth: 1.31,
        ut: 26.0e-3,
        k: 1.0,
        ucox: 20e-6,
        wl_vcr: 9.0 / 1.0,
        wl_snake: 1.0 / 115.0,
        dac_zero: 6.65,
        dac_scale: 2.63,
        dac_2r_div_r: 2.20,
        dac_term: false,
    },
    FilterInit {
        opamp_voltage: &OPAMP_VOLTAGE_8580,
        voice_voltage_range: 0.25,
        voice_dc_voltage: 4.80,
        c: 22e-9,
        vdd: 9.09,
        vth: 0.80,
        ut: 26.0e-3,
        k: 1.0,
        ucox: 100e-6,
        wl_vcr: 0.0,
        wl_snake: 0.0,
        dac_zero: 0.0,
        dac_scale: 0.0,
        dac_2r_div_r: 2.00,
        dac_term: true,
    },
];

const fn summer_offset(i: usize) -> usize {
    let mut v = 0;
    let mut k = 1;
    while k <= i {
        v += (2 + k - 1) << 16;
        k += 1;
    }
    v
}
const fn mixer_offset(i: usize) -> usize {
    if i == 0 {
        return 0;
    }
    let mut v = 1;
    let mut k = 2;
    while k <= i {
        v += (k - 1) << 16;
        k += 1;
    }
    v
}
const SUMMER_SIZE: usize = summer_offset(5);
const MIXER_SIZE: usize = mixer_offset(8);
const SUMMER_OFF: [usize; 5] = [summer_offset(0), summer_offset(1), summer_offset(2), summer_offset(3), summer_offset(4)];
const MIXER_OFF: [usize; 8] = [
    mixer_offset(0), mixer_offset(1), mixer_offset(2), mixer_offset(3),
    mixer_offset(4), mixer_offset(5), mixer_offset(6), mixer_offset(7),
];

#[derive(Clone, Copy, Default)]
struct Opamp {
    vx: u16,
    dvx: i16,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct ModelFilter {
    kvddt: i32,
    voice_scale_s14: i32,
    voice_dc: i32,
    ak: i32,
    bk: i32,
    #[allow(dead_code)]
    vc_min: i32,
    #[allow(dead_code)]
    vc_max: i32,
    vo_n16: f64,
    opamp_rev: Vec<u16>,
    summer: Vec<u16>,
    gain: Vec<u16>,      // [16][65536]
    resonance: Vec<u16>, // [16][65536]
    mixer: Vec<u16>,
    f0_dac: Vec<u16>,
}

struct Global {
    mf: [ModelFilter; 2],
    vcr_kvg: Vec<u16>,
    vcr_n_ids_term: Vec<u16>,
    n_snake: i32,
    n_param: i32,
    // instance defaults set during class init (Vw_bias, nVgt of the first instance)
    vw_bias0: i32,
    nvgt0: i32,
}

/// Filter::solve_gain (Newton-Raphson + bisection), all in wrapping i32.
fn solve_gain(opamp: &[Opamp], n: i32, vi: i32, x: &mut i32, kvddt: i32, ak0: i32, bk0: i32) -> i32 {
    let mut ak = ak0;
    let mut bk = bk0;
    let a = n.wrapping_add(1 << 7);
    let b = kvddt;
    let mut b_vi = b.wrapping_sub(vi);
    if b_vi < 0 {
        b_vi = 0;
    }
    let c = n.wrapping_mul(((b_vi as u32).wrapping_mul(b_vi as u32) >> 12) as i32);
    loop {
        let xk = *x;
        let vx = opamp[*x as usize].vx as i32;
        let dvx = opamp[*x as usize].dvx as i32;
        let mut vo = vx.wrapping_add(*x << 1).wrapping_sub(1 << 16);
        if vo >= (1 << 16) {
            vo = (1 << 16) - 1;
        } else if vo < 0 {
            vo = 0;
        }
        let mut b_vx = b.wrapping_sub(vx);
        if b_vx < 0 {
            b_vx = 0;
        }
        let mut b_vo = b.wrapping_sub(vo);
        if b_vo < 0 {
            b_vo = 0;
        }
        let f = a
            .wrapping_mul(((b_vx as u32).wrapping_mul(b_vx as u32) >> 12) as i32)
            .wrapping_sub(c)
            .wrapping_sub(((b_vo as u32).wrapping_mul(b_vo as u32) >> 5) as i32);
        let df = ((b_vo.wrapping_mul(dvx + (1 << 11)) >> 1).wrapping_sub(a.wrapping_mul(b_vx.wrapping_mul(dvx) >> 8))) >> 14;
        if df != 0 {
            *x = x.wrapping_sub(f.wrapping_div(df));
        }
        if *x == xk {
            return vo;
        }
        if f < 0 {
            ak = xk;
        } else {
            bk = xk;
        }
        if *x <= ak || *x >= bk {
            *x = (ak + bk) >> 1;
            if *x == ak {
                return vo;
            }
        }
    }
}

/// spline.h interpolate() with a PointPlotter<unsigned int>, forward differences.
fn interpolate(p: &[[f64; 2]], out: &mut [u32], res: f64) {
    let pn = p.len() - 1;
    let mut i0 = 0usize;
    while i0 + 2 != pn {
        let (p0, p1, p2, p3) = (p[i0], p[i0 + 1], p[i0 + 2], p[i0 + 3]);
        i0 += 1;
        if p1[0] == p2[0] {
            continue;
        }
        let (k1, k2);
        if p0[0] == p1[0] && p2[0] == p3[0] {
            k1 = (p2[1] - p1[1]) / (p2[0] - p1[0]);
            k2 = k1;
        } else if p0[0] == p1[0] {
            let kk2 = (p3[1] - p1[1]) / (p3[0] - p1[0]);
            k1 = (3.0 * (p2[1] - p1[1]) / (p2[0] - p1[0]) - kk2) / 2.0;
            k2 = kk2;
        } else if p2[0] == p3[0] {
            let kk1 = (p2[1] - p0[1]) / (p2[0] - p0[0]);
            k2 = (3.0 * (p2[1] - p1[1]) / (p2[0] - p1[0]) - kk1) / 2.0;
            k1 = kk1;
        } else {
            k1 = (p2[1] - p0[1]) / (p2[0] - p0[0]);
            k2 = (p3[1] - p1[1]) / (p3[0] - p1[0]);
        }
        // interpolate_forward_difference
        let (x1, y1, x2, y2) = (p1[0], p1[1], p2[0], p2[1]);
        let dx = x2 - x1;
        let dy0 = y2 - y1;
        let a = ((k1 + k2) - 2.0 * dy0 / dx) / (dx * dx);
        let b = ((k2 - k1) / dx - 3.0 * (x1 + x2) * a) / 2.0;
        let c = k1 - (3.0 * x1 * a + 2.0 * b) * x1;
        let d = y1 - ((x1 * a + b) * x1 + c) * x1;
        let mut y = ((a * x1 + b) * x1 + c) * x1 + d;
        let mut dy = (3.0 * a * (x1 + res) + 2.0 * b) * x1 * res + ((a * res + b) * res + c) * res;
        let mut d2y = (6.0 * a * (x1 + res) + 2.0 * b) * res * res;
        let d3y = 6.0 * a * res * res * res;
        let mut x = x1;
        while x <= x2 {
            let yy = if y < 0.0 { 0.0 } else { y };
            out[x as i32 as usize] = (yy + 0.5) as u32;
            y += dy;
            dy += d2y;
            d2y += d3y;
            x += res;
        }
    }
}

fn global() -> &'static Global {
    static G: OnceLock<Box<Global>> = OnceLock::new();
    G.get_or_init(|| {
        let mut tmp_n_param = [0f64; 2];
        let dac_bits = 11usize;
        let mut voltages = vec![0u32; 1 << 16];
        let mut opamp = vec![Opamp::default(); 1 << 16];
        let mut vcr_kvg = vec![0u16; 1 << 16];
        let mut vcr_n_ids_term = vec![0u16; 1 << 16];
        let mut n_snake = 0;
        let mut n_param = 0;
        let mut vw_bias0 = 0;
        let mut nvgt0 = 0;
        let rg = res_gain();
        let mut mfs: Vec<ModelFilter> = Vec::new();
        for m in 0..2 {
            let fi = &INIT[m];
            let ov = fi.opamp_voltage;
            let size = ov.len();
            let mut vmin = ov[0][0];
            let opamp_max = ov[0][1];
            let kvddt_v = fi.k * (fi.vdd - fi.vth);
            let vmax = if kvddt_v < opamp_max { opamp_max } else { kvddt_v };
            let denorm = vmax - vmin;
            let norm = 1.0 / denorm;
            let n16 = norm * ((1u32 << 16) - 1) as f64;
            let n30 = norm * ((1u32 << 30) - 1) as f64;
            let n31 = norm * ((1u32 << 31) - 1) as f64;
            let n14 = norm * (1u32 << 14) as f64;
            let mut mf = ModelFilter {
                kvddt: (n16 * (kvddt_v - vmin) + 0.5) as i32,
                voice_scale_s14: (n14 * fi.voice_voltage_range) as i32,
                voice_dc: (n16 * (fi.voice_dc_voltage - vmin)) as i32,
                ak: 0,
                bk: 0,
                vc_min: 0,
                vc_max: 0,
                vo_n16: n16,
                opamp_rev: vec![0; 1 << 16],
                summer: vec![0; SUMMER_SIZE],
                gain: vec![0; 16 << 16],
                resonance: vec![0; 16 << 16],
                mixer: vec![0; MIXER_SIZE],
                f0_dac: vec![0; 1 << 11],
            };
            tmp_n_param[m] = denorm * (1 << 13) as f64 * ((fi.ucox / 2.0) * 1.0e-6 / fi.c);
            let mut sv = vec![[0f64; 2]; size];
            for i in 0..size {
                sv[size - 1 - i][0] = n16 * (ov[i][1] - ov[i][0] + denorm) / 2.0;
                sv[size - 1 - i][1] = n31 * (ov[i][0] - vmin);
            }
            if sv[size - 1][0] > 65535.0 {
                sv[size - 1][0] = 65535.0;
                sv[size - 2][0] = 65535.0;
            }
            interpolate(&sv, &mut voltages, 1.0);
            mf.ak = (sv[0][0] + 0.5) as i32;
            mf.bk = (sv[size - 1][0] + 0.5) as i32;
            let mut j = 0usize;
            while (j as i32) < mf.ak {
                opamp[j] = Opamp { vx: 0, dvx: 0 };
                j += 1;
            }
            let mut f = voltages[j];
            while (j as i32) < mf.bk {
                let fp = f;
                f = voltages[j];
                let df = f.wrapping_sub(fp) as i32;
                opamp[j].vx = if f > (0xffffu32 << 15) { 0xffff } else { (f >> 15) as u16 };
                opamp[j].dvx = (df >> (15 - 11)) as i16;
                j += 1;
            }
            while j < (1 << 16) {
                opamp[j] = Opamp { vx: 0, dvx: 0 };
                j += 1;
            }
            let akk = mf.ak as usize;
            opamp[akk].dvx = opamp[akk + 1].dvx;
            let (kv, ak, bk) = (mf.kvddt, mf.ak, mf.bk);
            // summers
            let mut offset = 0usize;
            for k in 0..5 {
                let idiv = 2 + k as i32;
                let n_idiv = idiv << 7;
                let sz = (idiv << 16) as usize;
                let mut x = ak;
                for vi in 0..sz {
                    mf.summer[offset + vi] = solve_gain(&opamp, n_idiv, vi as i32 / idiv, &mut x, kv, ak, bk) as u16;
                }
                offset += sz;
            }
            // mixers
            let divider = if m == 0 { 6 } else { 5 };
            offset = 0;
            let mut sz = 1usize;
            for l in 0..8 {
                let mut idiv = l as i32;
                let n_idiv = (idiv << 7) * 8 / divider;
                if idiv == 0 {
                    idiv = 1;
                }
                let mut x = ak;
                for vi in 0..sz {
                    mf.mixer[offset + vi] = solve_gain(&opamp, n_idiv, vi as i32 / idiv, &mut x, kv, ak, bk) as u16;
                }
                offset += sz;
                sz = ((l + 1) << 16) as usize;
            }
            // gain
            let divider = if m == 0 { 12 } else { 16 };
            for n8 in 0..16i32 {
                let n = (n8 << 7) / divider;
                let mut x = ak;
                for vi in 0..(1 << 16) {
                    mf.gain[((n8 as usize) << 16) + vi as usize] = solve_gain(&opamp, n, vi, &mut x, kv, ak, bk) as u16;
                }
            }
            for i in 0..(1 << 16) {
                mf.opamp_rev[i] = opamp[i].vx;
            }
            mf.vc_max = (n30 * (ov[0][1] - ov[0][0])) as i32;
            mf.vc_min = (n30 * (ov[size - 1][1] - ov[size - 1][0])) as i32;
            if m == 0 {
                for n8 in 0..16i32 {
                    let n = (!n8 & 0xf) << (7 - 3);
                    let mut x = ak;
                    for vi in 0..(1 << 16) {
                        mf.resonance[((n8 as usize) << 16) + vi as usize] = solve_gain(&opamp, n, vi, &mut x, kv, ak, bk) as u16;
                    }
                }
                vw_bias0 = 0;
                n_snake = (fi.wl_snake * tmp_n_param[0] + 0.5) as i32;
                build_dac_table(&mut mf.f0_dac, dac_bits, fi.dac_2r_div_r, fi.dac_term);
                for n in 0..(1 << dac_bits) {
                    mf.f0_dac[n] = (n16 * (fi.dac_zero + mf.f0_dac[n] as f64 * fi.dac_scale / (1 << dac_bits) as f64 - vmin) + 0.5) as i32 as u16;
                }
                let k = fi.k;
                let kvddt2 = n16 * (k * (fi.vdd - fi.vth));
                vmin *= n16;
                for i in 0..(1usize << 16) {
                    let vg = kvddt2 - ((i as f64) * (1u32 << 16) as f64).sqrt();
                    vcr_kvg[i] = (k * vg - vmin + 0.5) as i32 as u16;
                }
                let kvt = fi.k * fi.vth;
                let ut = fi.ut;
                let is = ((2.0 * fi.ucox * ut * ut) / fi.k) * fi.wl_vcr;
                let n15 = n16 / 2.0;
                let n_is = n15 * 1.0e-6 / fi.c * is;
                for kvg_vx in 0..(1usize << 16) {
                    let log_term = (((kvg_vx as f64) / n16 - kvt) / (2.0 * ut)).exp().ln_1p();
                    vcr_n_ids_term[kvg_vx] = (n_is * log_term * log_term) as i32 as u16;
                }
            } else {
                for n8 in 0..16usize {
                    let mut x = ak;
                    for vi in 0..(1 << 16) {
                        mf.resonance[(n8 << 16) + vi as usize] = solve_gain(&opamp, rg[n8], vi, &mut x, kv, ak, bk) as u16;
                    }
                }
                n_param = (tmp_n_param[1] * 32.0 + 0.5) as i32;
                let vgt = (fi.voice_dc_voltage * 1.6) - fi.vth;
                nvgt0 = (n16 * (vgt - vmin) + 0.5) as i32;
                let dac_wl: u32 = 806;
                mf.f0_dac[0] = (dac_wl >> 8) as u16;
                for n in 1..(1usize << dac_bits) {
                    let mut wl: u32 = 0;
                    for i in 0..dac_bits {
                        let bitmask = 1u32 << i;
                        if (n as u32) & bitmask != 0 {
                            wl = wl.wrapping_add(dac_wl.wrapping_mul(bitmask << 1));
                        }
                    }
                    mf.f0_dac[n] = (wl >> 8) as u16;
                }
            }
            mfs.push(mf);
        }
        let mf1 = mfs.pop().unwrap();
        let mf0 = mfs.pop().unwrap();
        Box::new(Global { mf: [mf0, mf1], vcr_kvg, vcr_n_ids_term, n_snake, n_param, vw_bias0, nvgt0 })
    })
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Filter {
    enabled: bool,
    pub fc: u32,
    pub res: u32,
    pub filt: u32,
    pub mode: u32,
    pub vol: u32,
    voice_mask: u32,
    sum: u32,
    mix: u32,
    vhp: i32,
    vbp: i32,
    vbp_x: i32,
    vbp_vc: i32,
    vlp: i32,
    vlp_x: i32,
    vlp_vc: i32,
    ve: i32,
    v3: i32,
    v2: i32,
    v1: i32,
    model: ChipModel,
    vddt_vw_2: i32,
    vw_bias: i32,
    n_dac: i32,
    nvgt: i32,
}

impl Filter {
    pub fn new() -> Filter {
        let g = global();
        let mut f = Filter {
            enabled: true,
            fc: 0,
            res: 0,
            filt: 0,
            mode: 0,
            vol: 0,
            voice_mask: 0,
            sum: 0,
            mix: 0,
            vhp: 0,
            vbp: 0,
            vbp_x: 0,
            vbp_vc: 0,
            vlp: 0,
            vlp_x: 0,
            vlp_vc: 0,
            ve: 0,
            v3: 0,
            v2: 0,
            v1: 0,
            model: ChipModel::Mos6581,
            vddt_vw_2: 0,
            vw_bias: g.vw_bias0,
            n_dac: 0,
            nvgt: g.nvgt0,
        };
        f.enable_filter(true);
        f.set_chip_model(ChipModel::Mos6581);
        f.set_voice_mask(0x07);
        f.input(0);
        f.reset();
        f
    }

    pub fn enable_filter(&mut self, e: bool) {
        self.enabled = e;
        self.set_sum_mix();
    }

    pub fn adjust_filter_bias(&mut self, dac_bias: f64) {
        let g = global();
        self.vw_bias = (dac_bias * g.mf[0].vo_n16) as i32;
        self.set_w0();
        let fi = &INIT[1];
        let vg = fi.voice_dc_voltage * (dac_bias * 6.0 / 100.0 + 1.6);
        let vgt = vg - fi.vth;
        let vmin = fi.opamp_voltage[0][0];
        self.nvgt = (g.mf[1].vo_n16 * (vgt - vmin) + 0.5) as i32;
    }

    pub fn set_chip_model(&mut self, m: ChipModel) {
        self.model = m;
        self.vhp = 0;
        self.vbp = 0;
        self.vbp_x = 0;
        self.vbp_vc = 0;
        self.vlp = 0;
        self.vlp_x = 0;
        self.vlp_vc = 0;
    }

    pub fn set_voice_mask(&mut self, mask: u32) {
        self.voice_mask = 0xf0 | (mask & 0x0f);
        self.set_sum_mix();
    }

    pub fn reset(&mut self) {
        self.fc = 0;
        self.res = 0;
        self.filt = 0;
        self.mode = 0;
        self.vol = 0;
        self.vhp = 0;
        self.vbp = 0;
        self.vbp_x = 0;
        self.vbp_vc = 0;
        self.vlp = 0;
        self.vlp_x = 0;
        self.vlp_vc = 0;
        self.set_w0();
        self.set_sum_mix();
    }

    pub fn write_fc_lo(&mut self, v: u32) {
        self.fc = (self.fc & 0x7f8) | (v & 0x007);
        self.set_w0();
    }
    pub fn write_fc_hi(&mut self, v: u32) {
        self.fc = ((v << 3) & 0x7f8) | (self.fc & 0x007);
        self.set_w0();
    }
    pub fn write_res_filt(&mut self, v: u32) {
        self.res = (v >> 4) & 0x0f;
        self.filt = v & 0x0f;
        self.set_sum_mix();
    }
    pub fn write_mode_vol(&mut self, v: u32) {
        self.mode = v & 0xf0;
        self.set_sum_mix();
        self.vol = v & 0x0f;
    }

    fn set_w0(&mut self) {
        let g = global();
        let f = &g.mf[0];
        let vw = self.vw_bias + f.f0_dac[self.fc as usize] as i32;
        let d = f.kvddt.wrapping_sub(vw) as u32;
        self.vddt_vw_2 = (d.wrapping_mul(d) >> 1) as i32;
        let f1 = &g.mf[1];
        self.n_dac = g.n_param.wrapping_mul(f1.f0_dac[self.fc as usize] as i32) >> 15;
    }

    fn set_sum_mix(&mut self) {
        self.sum = (if self.enabled { self.filt } else { 0 }) & self.voice_mask;
        self.mix = (if self.enabled { (self.mode & 0x70) | ((!(self.filt | (self.mode & 0x80) >> 5)) & 0x0f) } else { 0x0f }) & self.voice_mask;
    }

    pub fn input(&mut self, sample: i16) {
        let f = &global().mf[self.model as usize];
        self.ve = ((sample as i32).wrapping_mul(f.voice_scale_s14).wrapping_mul(3) >> 14) + f.mixer[0] as i32;
    }

    #[inline]
    fn sum_input(&self) -> (i32, usize) {
        let s = self.sum & 0xf;
        let vals = [self.v1, self.v2, self.v3, self.ve];
        let mut vi = 0i32;
        let mut n = 0;
        for (b, v) in vals.iter().enumerate() {
            if s & (1 << b) != 0 {
                vi = vi.wrapping_add(*v);
                n += 1;
            }
        }
        (vi, SUMMER_OFF[n])
    }

    #[inline]
    fn solve_integrate_6581(&self, g: &Global, dt: i32, vi: i32, vx: &mut i32, vc: &mut i32, mf: &ModelFilter) -> i32 {
        let kvddt = mf.kvddt;
        let vgst = kvddt.wrapping_sub(*vx) as u32;
        let vgdt = kvddt.wrapping_sub(vi) as u32;
        let vgdt_2 = vgdt.wrapping_mul(vgdt);
        let n_i_snake = g.n_snake.wrapping_mul((vgst.wrapping_mul(vgst).wrapping_sub(vgdt_2) as i32) >> 15);
        let kvg = g.vcr_kvg[((self.vddt_vw_2 as u32).wrapping_add(vgdt_2 >> 1) >> 16) as usize] as i32;
        let mut vgs = kvg - *vx;
        if vgs < 0 {
            vgs = 0;
        }
        let mut vgd = kvg - vi;
        if vgd < 0 {
            vgd = 0;
        }
        let diff = g.vcr_n_ids_term[vgs as usize] as i32 - g.vcr_n_ids_term[vgd as usize] as i32;
        let n_i_vcr = ((diff as u32) << 15) as i32;
        *vc = vc.wrapping_sub(n_i_snake.wrapping_add(n_i_vcr).wrapping_mul(dt));
        *vx = mf.opamp_rev[((*vc >> 15) + (1 << 15)) as usize] as i32;
        *vx + (*vc >> 14)
    }

    #[inline]
    fn solve_integrate_8580(&self, dt: i32, vi: i32, vx: &mut i32, vc: &mut i32, mf: &ModelFilter) -> i32 {
        let vgst = self.nvgt.wrapping_sub(*vx) as u32;
        let vgdt: u32 = if vi < self.nvgt { self.nvgt.wrapping_sub(vi) as u32 } else { 0 };
        let n_i_rfc = self.n_dac.wrapping_mul((vgst.wrapping_mul(vgst).wrapping_sub(vgdt.wrapping_mul(vgdt)) as i32) >> 15);
        *vc = vc.wrapping_sub(n_i_rfc.wrapping_mul(dt));
        *vx = mf.opamp_rev[((*vc >> 15) + (1 << 15)) as usize] as i32;
        *vx + (*vc >> 14)
    }

    #[inline]
    fn step(&mut self, g: &Global, mf: &ModelFilter, dt: i32, vi: i32, offset: usize) {
        let (mut lx, mut lvc, mut bx, mut bvc) = (self.vlp_x, self.vlp_vc, self.vbp_x, self.vbp_vc);
        if self.model == ChipModel::Mos6581 {
            self.vlp = self.solve_integrate_6581(g, dt, self.vbp, &mut lx, &mut lvc, mf);
            self.vbp = self.solve_integrate_6581(g, dt, self.vhp, &mut bx, &mut bvc, mf);
        } else {
            self.vlp = self.solve_integrate_8580(dt, self.vbp, &mut lx, &mut lvc, mf);
            self.vbp = self.solve_integrate_8580(dt, self.vhp, &mut bx, &mut bvc, mf);
        }
        self.vlp_x = lx;
        self.vlp_vc = lvc;
        self.vbp_x = bx;
        self.vbp_vc = bvc;
        let idx = offset as i64 + mf.resonance[((self.res as usize) << 16) + self.vbp as usize] as i64 + self.vlp as i64 + vi as i64;
        self.vhp = mf.summer[idx as usize] as i32;
    }

    /// Filter::clock(voice1, voice2, voice3) — one cycle.
    #[inline]
    pub fn clock(&mut self, voice1: i32, voice2: i32, voice3: i32) {
        let g = global();
        let mf = &g.mf[self.model as usize];
        self.v1 = (voice1.wrapping_mul(mf.voice_scale_s14) >> 18) + mf.voice_dc;
        self.v2 = (voice2.wrapping_mul(mf.voice_scale_s14) >> 18) + mf.voice_dc;
        self.v3 = (voice3.wrapping_mul(mf.voice_scale_s14) >> 18) + mf.voice_dc;
        let (vi, offset) = self.sum_input();
        self.step(g, mf, 1, vi, offset);
    }

    pub fn clock_delta(&mut self, mut delta_t: i32, voice1: i32, voice2: i32, voice3: i32) {
        let g = global();
        let mf = &g.mf[self.model as usize];
        self.v1 = (voice1.wrapping_mul(mf.voice_scale_s14) >> 18) + mf.voice_dc;
        self.v2 = (voice2.wrapping_mul(mf.voice_scale_s14) >> 18) + mf.voice_dc;
        self.v3 = (voice3.wrapping_mul(mf.voice_scale_s14) >> 18) + mf.voice_dc;
        if !self.enabled {
            return;
        }
        let (vi, offset) = self.sum_input();
        let mut dtf = 3;
        while delta_t != 0 {
            if delta_t < dtf {
                dtf = delta_t;
            }
            self.step(g, mf, dtf, vi, offset);
            delta_t -= dtf;
        }
    }

    #[inline]
    pub fn output(&self) -> i16 {
        let mf = &global().mf[self.model as usize];
        let m = self.mix & 0x7f;
        let vals = [self.v1, self.v2, self.v3, self.ve, self.vlp, self.vbp, self.vhp];
        let mut vi = 0i32;
        let mut n = 0;
        for (b, v) in vals.iter().enumerate() {
            if m & (1 << b) != 0 {
                vi = vi.wrapping_add(*v);
                n += 1;
            }
        }
        let x = mf.mixer[(MIXER_OFF[n] as i64 + vi as i64) as usize] as usize;
        (mf.gain[((self.vol as usize) << 16) + x] as i32 - (1 << 15)) as i16
    }
}

impl Default for Filter {
    fn default() -> Self {
        Filter::new()
    }
}

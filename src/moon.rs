/*! SunCalc 2.1.4 · https://github.com/mourner/suncalc
Copyright (c) 2026, Volodymyr Agafonkin
All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are
permitted provided that the following conditions are met:

   1. Redistributions of source code must retain the above copyright notice, this list of
      conditions and the following disclaimer.

   2. Redistributions in binary form must reproduce the above copyright notice, this list
      of conditions and the following disclaimer in the documentation and/or other materials
      provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY
EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE
COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR
TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
*/
use std::f64::consts::PI;
fn sin(x: f64) -> f64 {
    x.sin()
}
fn cos(x: f64) -> f64 {
    x.cos()
}
fn tan(x: f64) -> f64 {
    x.tan()
}
fn asin(x: f64) -> f64 {
    x.asin()
}
const LON: &[i32] = &[
    0, 0, 1, 0, 6288774, -20905355, 2, 0, -1, 0, 1274027, -3699111, 2, 0, 0, 0, 658314, -2955968,
    0, 0, 2, 0, 213618, -569925, 0, 1, 0, 0, -185116, 48888, 0, 0, 0, 2, -114332, -3149, 2, 0, -2,
    0, 58793, 246158, 2, -1, -1, 0, 57066, -152138, 2, 0, 1, 0, 53322, -170733, 2, -1, 0, 0, 45758,
    -204586, 0, 1, -1, 0, -40923, -129620, 1, 0, 0, 0, -34720, 108743, 0, 1, 1, 0, -30383, 104755,
    2, 0, 0, -2, 15327, 10321, 0, 0, 1, 2, -12528, 0, 0, 0, 1, -2, 10980, 79661, 4, 0, -1, 0,
    10675, -34782, 0, 0, 3, 0, 10034, -23210, 4, 0, -2, 0, 8548, -21636, 2, 1, -1, 0, -7888, 24208,
    2, 1, 0, 0, -6766, 30824, 1, 0, -1, 0, -5163, -8379, 1, 1, 0, 0, 4987, -16675, 2, -1, 1, 0,
    4036, -12831, 2, 0, 2, 0, 3994, -10445, 4, 0, 0, 0, 3861, -11650, 2, 0, -3, 0, 3665, 14403, 0,
    1, -2, 0, -2689, -7003, 2, 0, -1, 2, -2602, 0, 2, -1, -2, 0, 2390, 10056, 1, 0, 1, 0, -2348,
    6322, 2, -2, 0, 0, 2236, -9884, 0, 1, 2, 0, -2120, 5751, 0, 2, 0, 0, -2069, 0, 2, -2, -1, 0,
    2048, -4950, 2, 0, 1, -2, -1773, 4130, 2, 0, 0, 2, -1595, 0, 4, -1, -1, 0, 1215, -3958, 0, 0,
    2, 2, -1110, 0, 3, 0, -1, 0, -892, 3258, 2, 1, 1, 0, -810, 2616, 4, -1, -2, 0, 759, -1897, 0,
    2, -1, 0, -713, -2117, 2, 2, -1, 0, -700, 2354, 2, 1, -2, 0, 691, 0, 2, -1, 0, -2, 596, 0, 4,
    0, 1, 0, 549, -1423, 0, 0, 4, 0, 537, -1117, 4, -1, 0, 0, 520, -1571, 1, 0, -2, 0, -487, -1739,
    2, 1, 0, -2, -399, 0, 0, 0, 2, -2, -381, -4421, 1, 1, 1, 0, 351, 0, 3, 0, -2, 0, -340, 0, 4, 0,
    -3, 0, 330, 0, 2, -1, 2, 0, 327, 0, 0, 2, 1, 0, -323, 1165, 1, 1, -1, 0, 299, 0, 2, 0, 3, 0,
    294, 0, 2, 0, -1, -2, 0, 8752,
];
const LAT: &[i32] = &[
    0, 0, 0, 1, 5128122, 0, 0, 1, 1, 280602, 0, 0, 1, -1, 277693, 2, 0, 0, -1, 173237, 2, 0, -1, 1,
    55413, 2, 0, -1, -1, 46271, 2, 0, 0, 1, 32573, 0, 0, 2, 1, 17198, 2, 0, 1, -1, 9266, 0, 0, 2,
    -1, 8822, 2, -1, 0, -1, 8216, 2, 0, -2, -1, 4324, 2, 0, 1, 1, 4200, 2, 1, 0, -1, -3359, 2, -1,
    -1, 1, 2463, 2, -1, 0, 1, 2211, 2, -1, -1, -1, 2065, 0, 1, -1, -1, -1870, 4, 0, -1, -1, 1828,
    0, 1, 0, 1, -1794, 0, 0, 0, 3, -1749, 0, 1, -1, 1, -1565, 1, 0, 0, 1, -1491, 0, 1, 1, 1, -1475,
    0, 1, 1, -1, -1410, 0, 1, 0, -1, -1344, 1, 0, 0, -1, -1335, 0, 0, 3, 1, 1107, 4, 0, 0, -1,
    1021, 4, 0, -1, 1, 833, 0, 0, 1, -3, 777, 4, 0, -2, 1, 671, 2, 0, 0, -3, 607, 2, 0, 2, -1, 596,
    2, -1, 1, -1, 491, 2, 0, -2, 1, -451, 0, 0, 3, -1, 439, 2, 0, 2, 1, 422, 2, 0, -3, -1, 421, 2,
    1, -1, 1, -366, 2, 1, 0, 1, -351, 4, 0, 0, 1, 331, 2, -1, 1, 1, 315, 2, -2, 0, -1, 302, 0, 0,
    1, 3, -283, 2, 1, 1, -1, -229, 1, 1, 0, -1, 223, 1, 1, 0, 1, 223, 0, 1, -2, -1, -220, 2, 1, -1,
    -1, -220, 1, 0, 1, 1, -185, 2, -1, -2, -1, 181, 0, 1, 2, 1, -177, 4, 0, -2, -1, 176, 4, -1, -1,
    -1, 166, 1, 0, 1, -1, -164, 4, 0, 1, -1, 132, 1, 0, -1, -1, -119, 4, -1, 0, -1, 115, 2, -2, 0,
    1, 107,
];
fn delta(d: f64) -> f64 {
    let y = 2000.0 + d / 365.2425;

    if y < 1920.0 {
        let t = y - 1900.0;
        return -2.79 + t * (1.494119 + t * (-0.0598939 + t * (0.0061966 - t * 0.000197)));
    }
    if y < 1941.0 {
        let t = y - 1920.0;
        return 21.20 + t * (0.84493 + t * (-0.076100 + t * 0.0020936));
    }
    if y < 1961.0 {
        let t = y - 1950.0;
        return 29.07 + t * (0.407 + t * (-1.0 / 233.0 + t / 2547.0));
    }
    if y < 1986.0 {
        let t = y - 1975.0;
        return 45.45 + t * (1.067 + t * (-1.0 / 260.0 - t / 718.0));
    }
    if y < 2005.0 {
        let t = y - 2000.0;
        return 63.86
            + t * (0.3345
                + t * (-0.060374 + t * (0.0017275 + t * (0.000651814 + t * 0.00002373599))));
    }
    if y < 2050.0 {
        let t = y - 2000.0;
        return 62.92 + t * (0.32217 + t * 0.005589);
    }
    let t = (y - 1820.0) / 100.0;
    -20.0 + 32.0 * t * t - 0.5628 * (2150.0 - y)
}

pub fn local(d: f64, latitude: f64, longitude: f64) -> [f32; 4] {
    let days = d;
    let rad = PI / 180.;
    let t = (d + delta(d) / 86400.) / 36525.;
    let (sun_ra, sun_dec) = {
        let l0 = rad * (280.46646 + t * (36000.76983 + t * 0.0003032));
        let m = rad * (357.52911 + t * (35999.05029 - t * 0.0001537));
        let sin_m = sin(m);
        let cos_m = cos(m);
        let c = rad
            * ((1.914602 - t * (0.004817 + t * 0.000014)) * sin_m
                + (0.019993 - 0.000101 * t) * 2.0 * sin_m * cos_m
                + 0.000289 * sin_m * (3.0 - 4.0 * sin_m * sin_m));
        let om = rad * (125.04 - 1934.136 * t);
        let l = l0 + c - rad * (0.00569 + 0.00478 * sin(om));

        let e = rad * (23.439291 - t * (0.0130042 + t * (0.00000016 - t * 0.000000504)))
            + rad * 0.00256 * cos(om);

        ((cos(e) * sin(l)).atan2(cos(l)), asin(sin(e) * sin(l)))
    };
    let lp = 218.3164477
        + t * (481267.88123421 + t * (-0.0015786 + t * (1.0 / 538841.0 - t / 65194000.0)));
    let d = 297.8501921
        + t * (445267.1114034 + t * (-0.0018819 + t * (1.0 / 545868.0 - t / 113065000.0)));
    let m = 357.5291092 + t * (35999.0502909 + t * (-0.0001536 + t / 24490000.0));
    let mp =
        134.9633964 + t * (477198.8675055 + t * (0.0087414 + t * (1.0 / 69699.0 - t / 14712000.0)));
    let f = 93.2720950
        + t * (483202.0175233 + t * (-0.0036539 + t * (-1.0 / 3526000.0 + t / 863310000.0)));
    let a1 = 119.75 + 131.849 * t;
    let a2 = 53.09 + 479264.290 * t;
    let a3 = 313.45 + 481266.484 * t;
    let e = 1.0 - t * (0.002516 + t * 0.0000074);

    let (mut sl, mut sr, mut sb) = (0., 0., 0.);
    let (fr, mpr) = (rad * f, rad * mp);
    for (terms, width) in [(LON, 6), (LAT, 5)] {
        for row in terms.chunks_exact(width) {
            let arg = rad
                * (row[0] as f64 * d + row[1] as f64 * m + row[2] as f64 * mp + row[3] as f64 * f);
            let factor = e.powi(row[1].abs());
            if width == 6 {
                sl += row[4] as f64 * factor * sin(arg);
                sr += row[5] as f64 * factor * cos(arg);
            } else {
                sb += row[4] as f64 * factor * sin(arg);
            }
        }
    }
    let a1r = rad * a1;
    let lpr = rad * lp;
    sl += 3958.0 * sin(a1r) + 1962.0 * sin(lpr - fr) + 318.0 * sin(rad * a2);
    sb += -2235.0 * sin(lpr)
        + 382.0 * sin(rad * a3)
        + 175.0 * sin(a1r - fr)
        + 175.0 * sin(a1r + fr)
        + 127.0 * sin(lpr - mpr)
        - 115.0 * sin(lpr + mpr);

    let om = rad * (125.04452 - 1934.136261 * t);
    let ls = rad * (280.4665 + 36000.7698 * t);
    let lm = rad * (218.3165 + 481267.8813 * t);
    let dpsi = (-17.20 * sin(om) - 1.32 * sin(2.0 * ls) - 0.23 * sin(2.0 * lm)
        + 0.21 * sin(2.0 * om))
        / 3600.0;
    let deps = (9.20 * cos(om) + 0.57 * cos(2.0 * ls) + 0.10 * cos(2.0 * lm)
        - 0.09 * cos(2.0 * om))
        / 3600.0;
    let eps0 = 23.439291 - t * (0.0130042 + t * (0.00000016 - t * 0.000000504));

    let eps = rad * (eps0 + deps);
    let l = rad * (lp + sl / 1e6 + dpsi);
    let b = rad * sb / 1e6;
    let ra = (sin(l) * cos(eps) - tan(b) * sin(eps)).atan2(cos(l));
    let dec = asin(sin(b) * cos(eps) + cos(b) * sin(eps) * sin(l));
    let dist = 385000.56 + sr / 1000.;
    let phi = latitude * rad;
    let hour = rad * (280.46061837 + 360.98564736629 * days + longitude) - ra;
    let geo = asin(sin(phi) * sin(dec) + cos(phi) * cos(dec) * cos(hour));
    let alt = geo - asin(6378.14 / dist * cos(geo));
    let h = alt.max(0.);
    let altitude = (alt + 0.0002967 / tan(h + 0.00312536 / (h + 0.08901179))) / rad;
    let azimuth = (sin(hour).atan2(cos(hour) * sin(phi) - tan(dec) * cos(phi)) / rad + 540.) % 360.;
    let pa = sin(hour).atan2(tan(phi) * cos(dec) - sin(dec) * cos(hour));
    let sep = (sin(sun_dec) * sin(dec) + cos(sun_dec) * cos(dec) * cos(sun_ra - ra)).acos();
    let inc = (149598000. * sin(sep)).atan2(dist - 149598000. * cos(sep));
    let angle = (cos(sun_dec) * sin(sun_ra - ra))
        .atan2(sin(sun_dec) * cos(dec) - cos(sun_dec) * sin(dec) * cos(sun_ra - ra));
    [
        0.5 + (azimuth - 180.) / 320.,
        0.43 - 0.37 * altitude / 90.,
        if altitude > 0. {
            (1. + cos(inc)) / 2.
        } else {
            0.
        },
        pa - angle - PI / 2.,
    ]
    .map(|x| x as f32)
}

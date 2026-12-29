// Runtime GPU block compressors for Atmosphere Desktop (D3D11 CS 5.0).
// - bc7CS: BC7 Mode 6 (4:1 compression, 7.7.7.7 + unique P-bits + 4-bit indices)
//          for opaque 4K color landscape textures (31.6 MB -> 7.9 MB).
// - bc4CS: BC4 (2:1 over R8, 8 bytes / 4x4 block) for single-channel sky masks
//          (10.5 MB mipmapped R8 -> 3.95 MB BC4).

cbuffer CompressParams : register(b0) {
    uint texWidth;
    uint texHeight;
    uint blocksX;
    uint blocksY;
};

Texture2D<float4> srcColor : register(t0);
RWTexture2D<uint4> outBC7 : register(u0);

static const float BC7_W4[16] = {
    0.0, 4.0, 9.0, 13.0, 17.0, 21.0, 26.0, 30.0,
    34.0, 38.0, 43.0, 47.0, 51.0, 55.0, 60.0, 64.0
};

float3 bc7Interp(float3 e0, float3 e1, uint idx) {
    float w = BC7_W4[idx];
    return floor(((64.0 - w) * e0 + w * e1 + 32.0) * (1.0 / 64.0));
}

uint bestIndex4(float3 p, float3 e0, float3 e1, float3 diff, float invLen2, out float bestErr) {
    float t = saturate(dot(p - e0, diff) * invLen2);
    int base = clamp((int)round(t * 15.0), 0, 15);
    uint best = (uint)base;
    float3 d = p - bc7Interp(e0, e1, best);
    bestErr = dot(d, d);
    if (base > 0) {
        uint c = (uint)(base - 1);
        float3 d1 = p - bc7Interp(e0, e1, c);
        float e = dot(d1, d1);
        if (e < bestErr) { bestErr = e; best = c; }
    }
    if (base < 15) {
        uint c = (uint)(base + 1);
        float3 d2 = p - bc7Interp(e0, e1, c);
        float e = dot(d2, d2);
        if (e < bestErr) { bestErr = e; best = c; }
    }
    return best;
}

uint4 packBC7Mode6(uint3 q0, uint3 q1, uint p0, uint p1, uint idx[16]) {
    uint a0 = 127u;
    uint a1 = 127u;
    uint w0 = 64u
        | (q0.r << 7)
        | (q1.r << 14)
        | (q0.g << 21)
        | ((q1.g & 15u) << 28);
    uint w1 = (q1.g >> 4)
        | (q0.b << 3)
        | (q1.b << 10)
        | (a0 << 17)
        | (a1 << 24)
        | (p0 << 31);
    uint w2 = p1
        | ((idx[0] & 7u) << 1)
        | (idx[1] << 4)
        | (idx[2] << 8)
        | (idx[3] << 12)
        | (idx[4] << 16)
        | (idx[5] << 20)
        | (idx[6] << 24)
        | (idx[7] << 28);
    uint w3 = idx[8]
        | (idx[9] << 4)
        | (idx[10] << 8)
        | (idx[11] << 12)
        | (idx[12] << 16)
        | (idx[13] << 20)
        | (idx[14] << 24)
        | (idx[15] << 28);
    return uint4(w0, w1, w2, w3);
}

[numthreads(8, 8, 1)]
void bc7CS(uint3 gid : SV_DispatchThreadID) {
    if (gid.x >= blocksX || gid.y >= blocksY) return;

    float3 px[16];
    float3 mean = 0.0;
    float3 bmin = 255.0;
    float3 bmax = 0.0;
    int2 base = int2(gid.xy * 4u);
    int2 maxCoord = int2(texWidth - 1u, texHeight - 1u);

    [unroll]
    for (int y = 0; y < 4; ++y) {
        [unroll]
        for (int x = 0; x < 4; ++x) {
            int2 coord = min(base + int2(x, y), maxCoord);
            float3 c = round(srcColor.Load(int3(coord, 0)).rgb * 255.0);
            int i = y * 4 + x;
            px[i] = c;
            mean += c;
            bmin = min(bmin, c);
            bmax = max(bmax, c);
        }
    }
    mean *= (1.0 / 16.0);

    uint2 outIdx = gid.xy;

    // Exact solid-block fast path (0/255 quantization error across all channels).
    if (all(bmax - bmin < 0.5)) {
        uint3 c = (uint3)clamp(round(mean), 0.0, 255.0);
        uint idx[16];
        bool hasZero = any(c == 0u);
        bool hasMax = any(c == 255u);
        if (!hasZero && hasMax) {
            // P0 = 1, P1 = 0, idx = 5 (w = 21/64): odd exact, even >= 2 exact.
            uint3 odd = c & 1u;
            uint3 q0 = odd * (c >> 1) + (1u - odd) * min((c >> 1), 127u);
            uint3 q1 = odd * ((c - 1u) >> 1) + (1u - odd) * ((max(c, 2u) - 2u) >> 1);
            [unroll] for (int i = 0; i < 16; ++i) idx[i] = 5u;
            outBC7[outIdx] = packBC7Mode6(q0, q1, 1u, 0u, idx);
        } else {
            // P0 = 0, P1 = 1, idx = 5 (w = 21/64): even exact, odd <= 253 exact.
            uint3 odd = c & 1u;
            uint3 q0 = c >> 1;
            uint3 q1 = odd * min((c >> 1) + 1u, 127u) + (1u - odd) * (c >> 1);
            [unroll] for (int i = 0; i < 16; ++i) idx[i] = 5u;
            outBC7[outIdx] = packBC7Mode6(q0, q1, 0u, 1u, idx);
        }
        return;
    }

    // Covariance matrix + 3-step power iteration for principal color axis.
    float c00 = 0, c01 = 0, c02 = 0, c11 = 0, c12 = 0, c22 = 0;
    [unroll]
    for (int i = 0; i < 16; ++i) {
        float3 d = px[i] - mean;
        c00 += d.x * d.x; c01 += d.x * d.y; c02 += d.x * d.z;
        c11 += d.y * d.y; c12 += d.y * d.z; c22 += d.z * d.z;
    }
    float3 axis = bmax - bmin;
    float axisLen = length(axis);
    axis = axisLen > 1e-4 ? (axis / axisLen) : float3(1.0, 1.0, 1.0);
    [unroll]
    for (int iter = 0; iter < 3; ++iter) {
        float3 nextAxis = float3(
            c00 * axis.x + c01 * axis.y + c02 * axis.z,
            c01 * axis.x + c11 * axis.y + c12 * axis.z,
            c02 * axis.x + c12 * axis.y + c22 * axis.z
        );
        float nl = length(nextAxis);
        if (nl > 1e-5) axis = nextAxis / nl;
    }

    float minProj = 1e9, maxProj = -1e9;
    float3 ep0 = bmin, ep1 = bmax;
    [unroll]
    for (int i = 0; i < 16; ++i) {
        float proj = dot(px[i] - mean, axis);
        if (proj < minProj) { minProj = proj; ep0 = px[i]; }
        if (proj > maxProj) { maxProj = proj; ep1 = px[i]; }
    }

    // Two least-squares endpoint refinement passes.
    [unroll]
    for (int passIdx = 0; passIdx < 2; ++passIdx) {
        float3 diff = ep1 - ep0;
        float len2 = dot(diff, diff);
        if (len2 < 1e-4) break;
        float invLen2 = 1.0 / len2;
        float a00 = 0, a01 = 0, a11 = 0;
        float3 b0 = 0, b1 = 0;
        [unroll]
        for (int i = 0; i < 16; ++i) {
            float t = saturate(dot(px[i] - ep0, diff) * invLen2);
            uint k = (uint)clamp((int)round(t * 15.0), 0, 15);
            float w = BC7_W4[k] * (1.0 / 64.0);
            float iw = 1.0 - w;
            a00 += iw * iw;
            a01 += iw * w;
            a11 += w * w;
            b0 += iw * px[i];
            b1 += w * px[i];
        }
        float det = a00 * a11 - a01 * a01;
        if (det > 1e-5) {
            float invDet = 1.0 / det;
            ep0 = clamp((a11 * b0 - a01 * b1) * invDet, 0.0, 255.0);
            ep1 = clamp((a00 * b1 - a01 * b0) * invDet, 0.0, 255.0);
        }
    }

    // Evaluate all 4 unique P-bit combinations (P0, P1) in {0, 1}^2.
    float bestTotalErr = 1e30;
    uint3 bestQ0 = 0, bestQ1 = 0;
    uint bestP0 = 0, bestP1 = 0;

    [unroll]
    for (uint combo = 0; combo < 4u; ++combo) {
        uint p0 = combo & 1u;
        uint p1 = (combo >> 1) & 1u;
        uint3 q0 = (uint3)clamp(round((ep0 - (float)p0) * 0.5), 0.0, 127.0);
        uint3 q1 = (uint3)clamp(round((ep1 - (float)p1) * 0.5), 0.0, 127.0);
        float3 d0 = float3(q0 * 2u + p0);
        float3 d1 = float3(q1 * 2u + p1);
        float3 diff = d1 - d0;
        float len2 = dot(diff, diff);
        float invLen2 = len2 > 1e-4 ? (1.0 / len2) : 0.0;
        float errSum = 0.0;
        [unroll]
        for (int i = 0; i < 16; ++i) {
            float pe;
            if (len2 <= 1e-4) {
                float3 dd = px[i] - d0;
                pe = dot(dd, dd);
            } else {
                bestIndex4(px[i], d0, d1, diff, invLen2, pe);
            }
            errSum += pe;
        }
        if (errSum < bestTotalErr) {
            bestTotalErr = errSum;
            bestQ0 = q0;
            bestQ1 = q1;
            bestP0 = p0;
            bestP1 = p1;
        }
    }

    float3 d0 = float3(bestQ0 * 2u + bestP0);
    float3 d1 = float3(bestQ1 * 2u + bestP1);
    float3 diff = d1 - d0;
    float len2 = dot(diff, diff);
    float invLen2 = len2 > 1e-4 ? (1.0 / len2) : 0.0;

    uint idx[16];
    [unroll]
    for (int i = 0; i < 16; ++i) {
        if (len2 <= 1e-4) {
            idx[i] = 0u;
        } else {
            float dummy;
            idx[i] = bestIndex4(px[i], d0, d1, diff, invLen2, dummy);
        }
    }

    // Anchor index 0 must have MSB == 0 (< 8). Swap endpoints and invert indices if needed.
    if (idx[0] >= 8u) {
        uint3 tq = bestQ0; bestQ0 = bestQ1; bestQ1 = tq;
        uint tp = bestP0; bestP0 = bestP1; bestP1 = tp;
        [unroll]
        for (int i = 0; i < 16; ++i) {
            idx[i] = 15u - idx[i];
        }
    }

    outBC7[outIdx] = packBC7Mode6(bestQ0, bestQ1, bestP0, bestP1, idx);
}

Texture2D<float> srcMask : register(t0);
RWTexture2D<uint2> outBC4 : register(u0);

uint2 packBC4(uint e0, uint e1, uint idx[16]) {
    uint lo = (e0 & 255u)
        | ((e1 & 255u) << 8)
        | (idx[0] << 16)
        | (idx[1] << 19)
        | (idx[2] << 22)
        | (idx[3] << 25)
        | (idx[4] << 28)
        | ((idx[5] & 1u) << 31);
    uint hi = (idx[5] >> 1)
        | (idx[6] << 2)
        | (idx[7] << 5)
        | (idx[8] << 8)
        | (idx[9] << 11)
        | (idx[10] << 14)
        | (idx[11] << 17)
        | (idx[12] << 20)
        | (idx[13] << 23)
        | (idx[14] << 26)
        | (idx[15] << 29);
    return uint2(lo, hi);
}

[numthreads(8, 8, 1)]
void bc4CS(uint3 gid : SV_DispatchThreadID) {
    if (gid.x >= blocksX || gid.y >= blocksY) return;

    float v[16];
    float bmin = 255.0, bmax = 0.0;
    float midMin = 255.0, midMax = 0.0;
    bool hasMid = false;
    int2 base = int2(gid.xy * 4u);
    int2 maxCoord = int2(texWidth - 1u, texHeight - 1u);

    [unroll]
    for (int y = 0; y < 4; ++y) {
        [unroll]
        for (int x = 0; x < 4; ++x) {
            int2 coord = min(base + int2(x, y), maxCoord);
            float s = round(srcMask.Load(int3(coord, 0)) * 255.0);
            int i = y * 4 + x;
            v[i] = s;
            bmin = min(bmin, s);
            bmax = max(bmax, s);
            if (s > 0.5 && s < 254.5) {
                midMin = min(midMin, s);
                midMax = max(midMax, s);
                hasMid = true;
            }
        }
    }

    uint2 outIdx = gid.xy;

    // Constant mask block (extremely common in sky masks: solid 0 or solid 255).
    if (bmax - bmin < 0.5) {
        uint e = (uint)clamp(round(bmin), 0.0, 255.0);
        uint idx[16];
        [unroll] for (int i = 0; i < 16; ++i) idx[i] = 0u;
        outBC4[outIdx] = packBC4(e, e, idx);
        return;
    }

    // Mode A: 8-step interpolation (e0 > e1).
    uint a0 = (uint)clamp(round(bmax), 1.0, 255.0);
    uint a1 = (uint)clamp(round(bmin), 0.0, 254.0);
    if (a0 <= a1) a0 = min(a1 + 1u, 255u);
    float palA[8];
    palA[0] = (float)a0;
    palA[1] = (float)a1;
    palA[2] = (6.0 * palA[0] + 1.0 * palA[1]) * (1.0 / 7.0);
    palA[3] = (5.0 * palA[0] + 2.0 * palA[1]) * (1.0 / 7.0);
    palA[4] = (4.0 * palA[0] + 3.0 * palA[1]) * (1.0 / 7.0);
    palA[5] = (3.0 * palA[0] + 4.0 * palA[1]) * (1.0 / 7.0);
    palA[6] = (2.0 * palA[0] + 5.0 * palA[1]) * (1.0 / 7.0);
    palA[7] = (1.0 * palA[0] + 6.0 * palA[1]) * (1.0 / 7.0);

    uint idxA[16];
    float errA = 0.0;
    [unroll]
    for (int i = 0; i < 16; ++i) {
        uint best = 0u;
        float bestE = abs(v[i] - palA[0]);
        [unroll]
        for (uint k = 1u; k < 8u; ++k) {
            float e = abs(v[i] - palA[k]);
            if (e < bestE) { bestE = e; best = k; }
        }
        idxA[i] = best;
        errA += bestE * bestE;
    }

    // Mode B: 6-step + exact 0 / 255 (e0 <= e1), ideal for sharp sky silhouettes.
    uint b0 = hasMid ? (uint)clamp(round(midMin), 0.0, 255.0) : 0u;
    uint b1 = hasMid ? (uint)clamp(round(midMax), 0.0, 255.0) : 255u;
    if (b0 > b1) { uint t = b0; b0 = b1; b1 = t; }
    float palB[8];
    palB[0] = (float)b0;
    palB[1] = (float)b1;
    palB[2] = (4.0 * palB[0] + 1.0 * palB[1]) * (1.0 / 5.0);
    palB[3] = (3.0 * palB[0] + 2.0 * palB[1]) * (1.0 / 5.0);
    palB[4] = (2.0 * palB[0] + 3.0 * palB[1]) * (1.0 / 5.0);
    palB[5] = (1.0 * palB[0] + 4.0 * palB[1]) * (1.0 / 5.0);
    palB[6] = 0.0;
    palB[7] = 255.0;

    uint idxB[16];
    float errB = 0.0;
    [unroll]
    for (int i = 0; i < 16; ++i) {
        uint best = 0u;
        float bestE = abs(v[i] - palB[0]);
        [unroll]
        for (uint k = 1u; k < 8u; ++k) {
            float e = abs(v[i] - palB[k]);
            if (e < bestE) { bestE = e; best = k; }
        }
        idxB[i] = best;
        errB += bestE * bestE;
    }

    outBC4[outIdx] = (errB < errA) ? packBC4(b0, b1, idxB) : packBC4(a0, a1, idxA);
}

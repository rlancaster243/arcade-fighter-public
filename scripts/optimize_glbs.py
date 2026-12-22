#!/usr/bin/env python3
"""
Optimize Tripo3D fighter GLBs for mobile + desktop WebGL2:
1. Primary GLBs (anim_bundle1.glb): downscale embedded 4K textures to 1024x1024
   (PNG for normal maps, JPEG q=88 for baseColor & metallicRoughness).
2. Secondary animation GLBs (anim_bundle2.glb, anim_idle.glb): strip all meshes,
   materials, textures, images, samplers, and skins, keeping only the skeleton
   node hierarchy and animation clips/samplers/channels/accessors.
"""
import io
import json
import os
import struct
import sys
from pathlib import Path
from PIL import Image


def read_glb(path: Path):
    data = path.read_bytes()
    magic, version, total_len = struct.unpack_from("<4sII", data, 0)
    if magic != b"glTF" or version != 2:
        raise ValueError(f"Not a glTF 2.0 GLB: {path}")
    offset = 12
    gltf_json = None
    bin_chunk = b""
    while offset < total_len:
        chunk_len, chunk_type = struct.unpack_from("<II", data, offset)
        offset += 8
        chunk_data = data[offset : offset + chunk_len]
        offset += chunk_len
        if chunk_type == 0x4E4F534A:  # JSON
            gltf_json = json.loads(chunk_data.decode("utf-8"))
        elif chunk_type == 0x004E4942:  # BIN
            bin_chunk = chunk_data
    return gltf_json, bin_chunk


def write_glb(path: Path, gltf_json: dict, bin_data: bytes):
    # Pad JSON to 4-byte boundary with spaces (0x20)
    json_bytes = json.dumps(gltf_json, separators=(",", ":")).encode("utf-8")
    json_pad = (4 - (len(json_bytes) % 4)) % 4
    json_bytes += b" " * json_pad

    # Pad BIN to 4-byte boundary with zeroes (0x00)
    bin_pad = (4 - (len(bin_data) % 4)) % 4
    bin_bytes = bin_data + (b"\x00" * bin_pad)

    total_len = 12 + 8 + len(json_bytes) + (8 + len(bin_bytes) if bin_bytes else 0)
    out = bytearray()
    out += struct.pack("<4sII", b"glTF", 2, total_len)
    out += struct.pack("<II", len(json_bytes), 0x4E4F534A)
    out += json_bytes
    if bin_bytes:
        out += struct.pack("<II", len(bin_bytes), 0x004E4942)
        out += bin_bytes

    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(bytes(out))


def align4(buf: bytearray):
    rem = len(buf) % 4
    if rem:
        buf += b"\x00" * (4 - rem)


def strip_secondary_anim_glb(src: Path, dst: Path):
    gltf, bin_chunk = read_glb(src)

    # Collect all accessor indices used by animations
    used_accessors = []
    acc_map = {}
    for anim in gltf.get("animations", []):
        for sampler in anim.get("samplers", []):
            for key in ("input", "output"):
                old_idx = sampler[key]
                if old_idx not in acc_map:
                    acc_map[old_idx] = len(used_accessors)
                    used_accessors.append(old_idx)
                sampler[key] = acc_map[old_idx]

    old_accessors = gltf.get("accessors", [])
    old_bvs = gltf.get("bufferViews", [])

    new_accessors = []
    new_bvs = []
    bv_map = {}
    new_bin = bytearray()

    for old_acc_idx in used_accessors:
        acc = dict(old_accessors[old_acc_idx])
        if "bufferView" in acc:
            old_bv_idx = acc["bufferView"]
            if old_bv_idx not in bv_map:
                old_bv = old_bvs[old_bv_idx]
                start = old_bv.get("byteOffset", 0)
                length = old_bv["byteLength"]
                align4(new_bin)
                new_offset = len(new_bin)
                new_bin += bin_chunk[start : start + length]
                nbv = {
                    "buffer": 0,
                    "byteOffset": new_offset,
                    "byteLength": length,
                }
                if "byteStride" in old_bv:
                    nbv["byteStride"] = old_bv["byteStride"]
                bv_map[old_bv_idx] = len(new_bvs)
                new_bvs.append(nbv)
            acc["bufferView"] = bv_map[old_bv_idx]
        new_accessors.append(acc)

    # Keep node hierarchy (names, children, TRS/matrix) but strip mesh/skin refs
    new_nodes = []
    for node in gltf.get("nodes", []):
        n = dict(node)
        n.pop("mesh", None)
        n.pop("skin", None)
        n.pop("weights", None)
        n.pop("camera", None)
        new_nodes.append(n)

    out_gltf = {
        "asset": gltf.get("asset", {"version": "2.0"}),
        "scene": gltf.get("scene", 0),
        "scenes": gltf.get("scenes", [{"nodes": []}]),
        "nodes": new_nodes,
        "animations": gltf.get("animations", []),
        "accessors": new_accessors,
        "bufferViews": new_bvs,
        "buffers": [{"byteLength": len(new_bin)}],
    }

    write_glb(dst, out_gltf, bytes(new_bin))


def downscale_primary_glb(src: Path, dst: Path, max_dim: int = 1024, jpeg_quality: int = 88):
    gltf, bin_chunk = read_glb(src)

    # Identify which image indices are normal maps
    textures = gltf.get("textures", [])
    normal_image_indices = set()
    for mat in gltf.get("materials", []):
        nt = mat.get("normalTexture")
        if nt is not None:
            tex_idx = nt.get("index")
            if tex_idx is not None and tex_idx < len(textures):
                src_idx = textures[tex_idx].get("source")
                if src_idx is not None:
                    normal_image_indices.add(src_idx)

    # Map bufferView index -> image index
    images = gltf.get("images", [])
    bv_to_img = {}
    for img_idx, img in enumerate(images):
        if "bufferView" in img:
            bv_to_img[img["bufferView"]] = img_idx

    old_bvs = gltf.get("bufferViews", [])
    new_bvs = []
    new_bin = bytearray()

    for bv_idx, old_bv in enumerate(old_bvs):
        start = old_bv.get("byteOffset", 0)
        length = old_bv["byteLength"]
        raw = bin_chunk[start : start + length]

        if bv_idx in bv_to_img:
            img_idx = bv_to_img[bv_idx]
            im = Image.open(io.BytesIO(raw))
            w, h = im.size
            if w > max_dim or h > max_dim:
                im = im.resize((min(w, max_dim), min(h, max_dim)), Image.Resampling.LANCZOS)

            buf = io.BytesIO()
            if img_idx in normal_image_indices:
                # Keep normal map lossless PNG for clean tangent-space shading
                if im.mode not in ("RGB", "RGBA"):
                    im = im.convert("RGB")
                im.save(buf, format="PNG", optimize=True)
                images[img_idx]["mimeType"] = "image/png"
            else:
                # BaseColor & metallicRoughness (ORM) -> high-quality JPEG
                if im.mode != "RGB":
                    im = im.convert("RGB")
                im.save(buf, format="JPEG", quality=jpeg_quality, optimize=True)
                images[img_idx]["mimeType"] = "image/jpeg"
            raw = buf.getvalue()

        align4(new_bin)
        new_offset = len(new_bin)
        new_bin += raw
        nbv = dict(old_bv)
        nbv["buffer"] = 0
        nbv["byteOffset"] = new_offset
        nbv["byteLength"] = len(raw)
        new_bvs.append(nbv)

    gltf["bufferViews"] = new_bvs
    gltf["buffers"] = [{"byteLength": len(new_bin)}]
    write_glb(dst, gltf, bytes(new_bin))


def main():
    if len(sys.argv) < 3:
        print("Usage: optimize_glbs.py <src_fighters_dir> <dst_fighters_dir> [max_dim=1024]")
        sys.exit(1)
    src_root = Path(sys.argv[1])
    dst_root = Path(sys.argv[2])
    max_dim = int(sys.argv[3]) if len(sys.argv) > 3 else 1024

    total_before = 0
    total_after = 0
    for src in sorted(src_root.glob("*/*.glb")):
        rel = src.relative_to(src_root)
        dst = dst_root / rel
        before = src.stat().st_size
        total_before += before
        if src.name == "anim_bundle1.glb":
            downscale_primary_glb(src, dst, max_dim=max_dim)
            mode = f"downscale {max_dim}px"
        else:
            strip_secondary_anim_glb(src, dst)
            mode = "strip-anim-only"
        after = dst.stat().st_size
        total_after += after
        print(f"  {str(rel):30s} {before/1048576:6.2f} -> {after/1048576:5.2f} MiB ({mode})")

    print(f"TOTAL: {total_before/1048576:.2f} MiB -> {total_after/1048576:.2f} MiB ({(1 - total_after/total_before)*100:.1f}% reduction)")


if __name__ == "__main__":
    main()

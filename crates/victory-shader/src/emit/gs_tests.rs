//! End-to-end tests of translated GFX10 geometry shaders (`HwStage::Gs`):
//! synthetic `GS_VoxelizeGeneric_*`-style programs lowered to DXIL, validated by
//! `dxil.dll` when present, and compiled into D3D12 PSOs (and drawn) on both
//! the hardware GPU and WARP.

use std::collections::HashMap;

use super::bitcode::{Attr, Term};
use super::container::{self, Psv, SigElement};
use super::host::{Draw, Host};
use super::shader::{Geometry, Shader};
use super::{HostShader, validator};
use crate::dxbc::{Container, FourCC};
use crate::io::{Input, Io};
use crate::native::{HwStage, NativeProgram, StageIo};
use crate::resource::Resources;
use crate::{ShaderError, ir, structure};

fn sig_el(name: &str, kind: u8, comp: u8, interp: u8, row: u32, cols: u8, usage: u8) -> SigElement {
    SigElement {
        name: name.into(),
        index: 0,
        kind,
        comp,
        interp,
        row: Some(row),
        col: 0,
        cols,
        usage,
        half: false,
    }
}

/// Minimal pass-through VS and PS matching `(SV_Position, TEXCOORD0)`.
fn pass_through() -> (HostShader, HostShader) {
    let position = sig_el("SV_Position", 3, 9, 4, 0, 4, 15);
    let coord = sig_el("TEXCOORD", 0, 9, 2, 1, 4, 15);

    let mut vs = Shader::new(false);
    vs.inputs = vec![
        sig_el("POSITION", 0, 9, 0, 0, 4, 15),
        SigElement {
            interp: 0,
            ..coord.clone()
        },
    ];
    vs.outputs = vec![position.clone(), coord.clone()];

    let mut ps = Shader::new(true);
    ps.inputs = vec![
        SigElement {
            usage: 0,
            ..position
        },
        coord,
    ];
    ps.outputs = vec![sig_el("SV_Target", 16, 9, 0, 0, 4, 15)];

    for (s, copies) in [(&mut vs, &[(0, 0), (1, 1)][..]), (&mut ps, &[(1, 0)][..])] {
        let b = s.entry;
        for &(from, to) in copies {
            for col in 0..4 {
                let args = [s.m.i32(from), s.m.i32(0), s.m.i8(col), s.m.undef(s.t.i32)];
                let v = s.op(b, "loadInput.f32", Attr::ReadNone, s.t.f32, 4, &args);
                let args = [s.m.i32(to), s.m.i32(0), s.m.i8(col), v];
                s.op(b, "storeOutput.f32", Attr::NoUnwind, s.t.void, 5, &args);
            }
        }
        s.m.terminate(b, Term::Ret);
    }

    let host = |stage, s: Shader| HostShader {
        stage,
        dxil: s.finish(),
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
    };
    (host(HwStage::Vs, vs), host(HwStage::Ps, ps))
}

/// Builds a mock console DXBC container carrying `ISG1`, `OSG1`, `PSV0`, and a dummy `DXIL` part.
fn mock_gs_container(
    inputs: &[SigElement],
    outputs: &[SigElement],
    geometry: Option<Geometry>,
    stage: u8,
) -> Vec<u8> {
    let isg1 = container::signature(inputs, true);
    let osg1 = container::signature(outputs, false);
    let psv0 = geometry.map(|g| {
        container::psv(&Psv {
            stage,
            flag: outputs.iter().any(|o| o.kind == 3),
            inputs,
            outputs,
            prims: &[],
            mesh: None,
            geometry: Some(g),
            bindings: &[],
            threads: [0; 3],
            wave_size: None,
        })
    });
    let dummy_dxil = [0u8; 24];
    let mut parts: Vec<(&[u8; 4], &[u8])> = vec![
        (b"ISG1", &isg1),
        (b"OSG1", &osg1),
        (b"DXIL", &dummy_dxil),
    ];
    if let Some(ref psv) = psv0 {
        parts.push((b"PSV0", psv));
    }
    container::build(&parts)
}

/// Builds a synthetic GFX10 `HwStage::Gs` shader modeled after `GS_VoxelizeGeneric_*`:
/// merged-wave EXEC setup (`s_bfm_b64`), GSVS ring base (`s_load_dword s0, s[8:9], 0xb8`),
/// per-vertex `ds_read2_b32` + `ds_write2_b32` for 3 vertices, `s_sendmsg(MSG_GS, EMIT)` x3,
/// `CUT`, and `MSG_GS_DONE`.
fn synthetic_voxelize_gs() -> (NativeProgram, ir::Program, structure::Structured, Resources, Io) {
    let mut words: Vec<u32> = vec![
        0x9400_FF03,
        0x0008_0008, // 0: s_bfe_i32 s0, s3, 0x00080008
        0x92FE_8000, // 1: s_bfm_b64 exec, s0, 0
        0xBF06_C000, // 2: s_cmp_eq_u32 s0, 64
        0x85FE_7EC1, // 3: s_cselect_b64 exec, -1, exec
        0xF400_0004,
        0xFA00_00B8, // 4: s_load_dword s0, s[8:9], 0xb8
        0x3404_0482, // 5: v_lshlrev_b32 v2, 2, v2
        0x3406_0682, // 6: v_lshlrev_b32 v3, 2, v3
    ];

    let mut gs_loads = HashMap::new();
    let mut gs_stores = HashMap::new();
    let mut idx = 7usize;

    for v in 0..3u32 {
        let base_dw = v * 8;
        // ds_read2_b32 v[10..17], v2
        words.extend([0xD8DC_0100, 0x0A00_0002]);
        gs_loads.insert((0, idx), vec![(v, 0), (v, 4)]);
        idx += 1;

        words.extend([0xD8DC_0302, 0x0C00_0002]);
        gs_loads.insert((0, idx), vec![(v, 8), (v, 12)]);
        idx += 1;

        words.extend([0xD8DC_0504, 0x0E00_0002]);
        gs_loads.insert((0, idx), vec![(v, 16), (v, 20)]);
        idx += 1;

        words.extend([0xD8DC_0706, 0x1000_0002]);
        gs_loads.insert((0, idx), vec![(v, 24), (v, 28)]);
        idx += 1;

        // ds_write2_b32 v3, v10..17
        words.extend([0xD838_0100, 0x000B_0A03]);
        gs_stores.insert((0, idx), vec![base_dw, base_dw + 1]);
        idx += 1;

        words.extend([0xD838_0302, 0x000D_0C03]);
        gs_stores.insert((0, idx), vec![base_dw + 2, base_dw + 3]);
        idx += 1;

        words.extend([0xD838_0504, 0x000F_0E03]);
        gs_stores.insert((0, idx), vec![base_dw + 4, base_dw + 5]);
        idx += 1;

        words.extend([0xD838_0706, 0x0011_1003]);
        gs_stores.insert((0, idx), vec![base_dw + 6, base_dw + 7]);
        idx += 1;

        // s_sendmsg(MSG_GS=2, EMIT=2, stream=0)
        words.push(0xBF90_0022);
        idx += 1;
    }

    words.extend([
        0xBF90_0012, // s_sendmsg(MSG_GS=2, CUT=1, stream=0)
        0xBF90_0003, // s_sendmsg(MSG_GS_DONE=3, NOP=0, stream=0)
        0xBF81_0000, // s_endpgm
    ]);

    let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let native = NativeProgram {
        stage: HwStage::Gs,
        wave64: true,
        vgprs: 20,
        layout: Vec::new(),
        used: Vec::new(),
        io: StageIo::None,
        code,
    };

    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = Resources {
        gs_ring_loads: vec![(0, 4)],
        ..Default::default()
    };
    let s3 = p
        .inputs
        .iter()
        .find(|&&(r, _)| r == ir::Reg::S(3))
        .expect("s3 MergedWaveInfo input")
        .1;
    let io = Io {
        inputs: vec![(s3, Input::MergedWaveInfo)],
        gs_loads,
        gs_stores,
        ..Default::default()
    };
    (native, p, st, res, io)
}

#[test]
fn a_voxelization_geometry_shader_compiles_on_the_host() {
    let (native, p, st, res, io) = synthetic_voxelize_gs();
    let inputs = [
        sig_el("SV_Position", 3, 9, 0, 0, 4, 0),
        sig_el("TEXCOORD", 0, 9, 0, 1, 4, 0),
    ];
    let outputs = [
        sig_el("SV_Position", 3, 9, 0, 0, 4, 0),
        sig_el("TEXCOORD", 0, 9, 0, 1, 4, 0),
    ];
    let geom = Geometry {
        input_primitive: 3,
        output_topology: 5,
        stream_mask: 1,
        max_vertices: 3,
        instances: 1,
    };
    let container_bytes = mock_gs_container(&inputs, &outputs, Some(geom), 2);
    let container = Container::parse(&container_bytes).expect("parse container");
    let gs = super::emit(&container, &native, &p, &st, &io, &res).expect("emit GS");

    assert_eq!(gs.stage, HwStage::Gs);
    let out_container = Container::parse(&gs.dxil).expect("parse emitted DXIL container");
    assert_eq!(out_container.part(FourCC::DXIL).unwrap().data[..4], [0x66, 0, 2, 0]);
    let psv = out_container.part(FourCC::PSV0).unwrap().data;
    assert_eq!(psv[4..17], [3, 0, 0, 0, 5, 0, 0, 0, 1, 0, 0, 0, 1]);
    assert_eq!(psv[28..34], [2, 0, 3, 0, 2, 2]);

    if let Ok(mut v) = validator::Validator::load(validator::Validator::default_path().as_deref()) {
        v.validate(&mut gs.dxil.clone())
            .expect("GS DXIL validation failed");
    } else {
        eprintln!("no dxil.dll; validation skipped");
    }

    let (vs, ps) = pass_through();
    let _one = super::valu_tests::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut compiled = 0;
    for (label, warp) in [("hardware", false), ("warp", true)] {
        let host = match Host::new(warp) {
            Ok(host) => host,
            Err(e) => {
                eprintln!("no SM 6.6 {label} device ({e}); skipped");
                continue;
            }
        };
        let root = host.root_signature(&vs, &ps).expect("root_signature");
        let pso = host
            .pipeline_with_gs(&root, &vs.dxil, Some(&gs.dxil), &ps.dxil)
            .unwrap_or_else(|e| panic!("{label}: pipeline_with_gs failed: {e}"));

        // Also draw one full-target triangle to verify runtime execution.
        let v0 = [-1.0f32, 3.0, 0.5, 1.0, 0.25, 0.5, 0.75, 1.0];
        let v1 = [3.0f32, -1.0, 0.5, 1.0, 0.25, 0.5, 0.75, 1.0];
        let v2 = [-1.0f32, -1.0, 0.5, 1.0, 0.25, 0.5, 0.75, 1.0];
        let vertices = [v0, v1, v2].concat();
        let d = Draw {
            roots: Vec::new(),
            textures: &[],
            samplers: &[],
            vertices: &vertices,
            stride: 32,
            size: (4, 4),
            mesh_groups: 0,
        };
        let image = host
            .draw(&root, &pso, &d)
            .unwrap_or_else(|e| panic!("{label}: draw failed: {e}"));
        for texel in &image {
            let want = [0.25f32, 0.5, 0.75, 1.0];
            assert!(
                texel.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4),
                "{label}: unexpected texel {texel:?}"
            );
        }
        compiled += 1;
    }
    if compiled == 0 {
        eprintln!("no SM 6.6 device (hardware or WARP); PSO check skipped");
    }
}

#[test]
fn geometry_shader_without_or_with_non_gs_psv0_is_refused() {
    let (native, p, st, res, io) = synthetic_voxelize_gs();
    let sig = [sig_el("SV_Position", 3, 9, 0, 0, 4, 0)];

    let no_psv = mock_gs_container(&sig, &sig, None, 2);
    let c_no_psv = Container::parse(&no_psv).unwrap();
    assert!(matches!(
        super::emit(&c_no_psv, &native, &p, &st, &io, &res),
        Err(ShaderError::Unsupported { .. })
    ));

    let geom = Geometry {
        input_primitive: 3,
        output_topology: 5,
        stream_mask: 1,
        max_vertices: 3,
        instances: 1,
    };
    let wrong_stage = mock_gs_container(&sig, &sig, Some(geom), 1);
    let c_wrong = Container::parse(&wrong_stage).unwrap();
    assert!(matches!(
        super::emit(&c_wrong, &native, &p, &st, &io, &res),
        Err(ShaderError::Unsupported { .. })
    ));
}

#[test]
fn a_five_row_sparse_geometry_shader_compiles_and_draws() {
    // Models the 190 GS_VoxelizeGeneric_* programs (0xf0 byte / 20 dword output stride per vertex):
    // OSG1 rows: 0=SV_Position.xyzw (f32), 1=TEXCOORD0.x (u32), 2=TEXCOORD1.xyzw (f32),
    // 3=TEXCOORD2.xy (f32), 4=TEXCOORD3.xyz (f32).
    let mut words: Vec<u32> = vec![
        0x9400_FF03,
        0x0008_0008, // 0: s_bfe_i32 s0, s3, 0x00080008
        0x92FE_8000, // 1: s_bfm_b64 exec, s0, 0
        0xBF06_C000, // 2: s_cmp_eq_u32 s0, 64
        0x85FE_7EC1, // 3: s_cselect_b64 exec, -1, exec
        0xF400_0004,
        0xFA00_00B8, // 4: s_load_dword s0, s[8:9], 0xb8
        0x3404_0482, // 5: v_lshlrev_b32 v2, 2, v2
        0x3406_0682, // 6: v_lshlrev_b32 v3, 2, v3
    ];
    let mut gs_loads = HashMap::new();
    let mut gs_stores = HashMap::new();
    let mut idx = 7usize;

    for v in 0..3u32 {
        let base_dw = v * 20;
        // Read ISG1 row 0 (SV_Position.xyzw -> v[10..14]) and row 1 (TEXCOORD0.xy -> v[14..16]).
        for (byte_base, dst) in [(0u32, 0x0A00u32), (8, 0x0C00), (16, 0x0E00)] {
            words.extend([0xD8DC_0100, (dst << 16) | 0x0002]);
            gs_loads.insert((0, idx), vec![(v, byte_base), (v, byte_base + 4)]);
            idx += 1;
        }
        // Write sparse OSG1 dwords: 0..4 (pos), 4 (u32), 8..12 (color), 12..14 (uv2), 16..18 + 18 (norm).
        for (dwords, enc_regs) in [
            ([base_dw, base_dw + 1], 0x000B_0A03u32),
            ([base_dw + 2, base_dw + 3], 0x000D_0C03),
            ([base_dw + 4, base_dw + 8], 0x000E_0E03),
            ([base_dw + 9, base_dw + 10], 0x000F_0F03),
            ([base_dw + 11, base_dw + 12], 0x000E_0E03),
            ([base_dw + 13, base_dw + 16], 0x000D_0F03),
            ([base_dw + 17, base_dw + 18], 0x000C_0B03),
        ] {
            words.extend([0xD838_0100, enc_regs]);
            gs_stores.insert((0, idx), dwords.to_vec());
            idx += 1;
        }
        words.push(0xBF90_0022); // s_sendmsg(MSG_GS, EMIT, stream=0)
        idx += 1;
    }
    words.extend([0xBF90_0012, 0xBF90_0003, 0xBF81_0000]);

    let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let native = NativeProgram {
        stage: HwStage::Gs,
        wave64: true,
        vgprs: 20,
        layout: Vec::new(),
        used: Vec::new(),
        io: StageIo::None,
        code,
    };
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = Resources {
        gs_ring_loads: vec![(0, 4)],
        ..Default::default()
    };
    let s3 = p.inputs.iter().find(|&&(r, _)| r == ir::Reg::S(3)).unwrap().1;
    let io = Io {
        inputs: vec![(s3, Input::MergedWaveInfo)],
        gs_loads,
        gs_stores,
        ..Default::default()
    };

    let gs_inputs = [
        sig_el("SV_Position", 3, 9, 0, 0, 4, 0),
        sig_el("TEXCOORD", 0, 9, 0, 1, 2, 0),
    ];
    let gs_outputs = [
        sig_el("SV_Position", 3, 9, 0, 0, 4, 0),
        SigElement {
            index: 0,
            ..sig_el("TEXCOORD", 0, 5, 0, 1, 1, 0)
        },
        SigElement {
            index: 1,
            ..sig_el("TEXCOORD", 0, 9, 0, 2, 4, 0)
        },
        SigElement {
            index: 2,
            ..sig_el("TEXCOORD", 0, 9, 0, 3, 2, 0)
        },
        SigElement {
            index: 3,
            ..sig_el("TEXCOORD", 0, 9, 0, 4, 3, 0)
        },
    ];
    let geom = Geometry {
        input_primitive: 3,
        output_topology: 5,
        stream_mask: 1,
        max_vertices: 3,
        instances: 1,
    };
    let container_bytes = mock_gs_container(&gs_inputs, &gs_outputs, Some(geom), 2);
    let container = Container::parse(&container_bytes).expect("parse container");
    let gs = super::emit(&container, &native, &p, &st, &io, &res).expect("emit 5-row GS");

    if let Ok(mut v) = validator::Validator::load(validator::Validator::default_path().as_deref()) {
        v.validate(&mut gs.dxil.clone())
            .expect("5-row GS DXIL validation failed");
    }

    let (vs, _) = pass_through();
    let mut ps_s = Shader::new(true);
    ps_s.inputs = vec![
        SigElement {
            usage: 0,
            ..sig_el("SV_Position", 3, 9, 4, 0, 4, 0)
        },
        SigElement {
            index: 0,
            ..sig_el("TEXCOORD", 0, 5, 1, 1, 1, 0)
        },
        SigElement {
            index: 1,
            ..sig_el("TEXCOORD", 0, 9, 2, 2, 4, 15)
        },
        SigElement {
            index: 2,
            ..sig_el("TEXCOORD", 0, 9, 2, 3, 2, 0)
        },
        SigElement {
            index: 3,
            ..sig_el("TEXCOORD", 0, 9, 2, 4, 3, 0)
        },
    ];
    ps_s.outputs = vec![sig_el("SV_Target", 16, 9, 0, 0, 4, 15)];
    let b = ps_s.entry;
    for col in 0..4u8 {
        let args = [ps_s.m.i32(2), ps_s.m.i32(0), ps_s.m.i8(col), ps_s.m.undef(ps_s.t.i32)];
        let v = ps_s.op(b, "loadInput.f32", Attr::ReadNone, ps_s.t.f32, 4, &args);
        let args = [ps_s.m.i32(0), ps_s.m.i32(0), ps_s.m.i8(col), v];
        ps_s.op(b, "storeOutput.f32", Attr::NoUnwind, ps_s.t.void, 5, &args);
    }
    ps_s.m.terminate(b, Term::Ret);
    let ps = HostShader {
        stage: HwStage::Ps,
        dxil: ps_s.finish(),
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
    };

    let _one = super::valu_tests::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    for (label, warp) in [("hardware", false), ("warp", true)] {
        let Ok(host) = Host::new(warp) else {
            continue;
        };
        let root = host.root_signature(&vs, &ps).expect("root_signature");
        let _pso = host
            .pipeline_with_gs(&root, &vs.dxil, Some(&gs.dxil), &ps.dxil)
            .unwrap_or_else(|e| panic!("{label}: 5-row pipeline_with_gs failed: {e}"));
    }
}

#[test]
fn unsupported_geometry_configurations_are_refused() {
    let inputs = [
        sig_el("SV_Position", 3, 9, 0, 0, 4, 0),
        sig_el("TEXCOORD", 0, 9, 0, 1, 4, 0),
    ];
    let outputs = [
        sig_el("SV_Position", 3, 9, 0, 0, 4, 0),
        sig_el("TEXCOORD", 0, 9, 0, 1, 4, 0),
    ];
    let valid_geom = Geometry {
        input_primitive: 3,
        output_topology: 5,
        stream_mask: 1,
        max_vertices: 3,
        instances: 1,
    };

    // 1. Unsupported stream_mask (>1).
    let (native, p, st, res, io) = synthetic_voxelize_gs();
    let stream_mask_bytes = mock_gs_container(
        &inputs,
        &outputs,
        Some(Geometry {
            stream_mask: 3,
            ..valid_geom
        }),
        2,
    );
    let c_stream_mask = Container::parse(&stream_mask_bytes).unwrap();
    assert!(matches!(
        super::emit(&c_stream_mask, &native, &p, &st, &io, &res),
        Err(ShaderError::Unsupported { .. })
    ));

    let valid_bytes = mock_gs_container(&inputs, &outputs, Some(valid_geom), 2);
    let c_valid = Container::parse(&valid_bytes).unwrap();

    // 2. Store past max_vertices (vertex 3 when max_vertices == 3).
    let (native, p, st, res, mut io_oob_store) = synthetic_voxelize_gs();
    let first_store = *io_oob_store.gs_stores.keys().next().unwrap();
    io_oob_store.gs_stores.insert(first_store, vec![24, 25]);
    assert!(matches!(
        super::emit(&c_valid, &native, &p, &st, &io_oob_store, &res),
        Err(ShaderError::Unsupported { .. })
    ));

    // 3. Load past input_primitive (vertex 3 for Triangle == 3).
    let (native, p, st, res, mut io_oob_load) = synthetic_voxelize_gs();
    let first_load = *io_oob_load.gs_loads.keys().next().unwrap();
    io_oob_load.gs_loads.insert(first_load, vec![(3, 0), (3, 4)]);
    assert!(matches!(
        super::emit(&c_valid, &native, &p, &st, &io_oob_load, &res),
        Err(ShaderError::Unsupported { .. })
    ));

    // 4. Non-zero stream s_sendmsg(MSG_GS, EMIT, stream=1 -> 0xBF90_0122).
    let mut words_stream1: Vec<u32> = vec![0xBF90_0122, 0xBF90_0003, 0xBF81_0000];
    let code_stream1: Vec<u8> = words_stream1.drain(..).flat_map(|w| w.to_le_bytes()).collect();
    let native_s1 = NativeProgram {
        stage: HwStage::Gs,
        wave64: true,
        vgprs: 8,
        layout: Vec::new(),
        used: Vec::new(),
        io: StageIo::None,
        code: code_stream1,
    };
    let p_s1 = ir::build(&native_s1.code, native_s1.wave64, native_s1.vgprs).unwrap();
    let st_s1 = structure::structure(&p_s1).unwrap();
    assert!(matches!(
        super::emit(&c_valid, &native_s1, &p_s1, &st_s1, &Io::default(), &Resources::default()),
        Err(ShaderError::Unsupported { .. })
    ));

    // 5. s_sendmsg(EMIT) inside a CFG loop is refused.
    let loop_words = [
        0xBE84_0380u32, // s_mov_b32 s4, 0
        0xBF90_0022,    // s_sendmsg(MSG_GS, EMIT, stream=0)
        0x8004_8104,    // s_add_u32 s4, s4, 1
        0xBF0A_8404,    // s_cmp_lt_u32 s4, 4
        0xBF85_FFFC,    // s_cbranch_scc1 -> back to s_sendmsg
        0xBF90_0003,    // s_sendmsg(MSG_GS_DONE)
        0xBF81_0000,    // s_endpgm
    ];
    let loop_code: Vec<u8> = loop_words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let native_loop = NativeProgram {
        stage: HwStage::Gs,
        wave64: true,
        vgprs: 8,
        layout: Vec::new(),
        used: Vec::new(),
        io: StageIo::None,
        code: loop_code,
    };
    let p_loop = ir::build(&native_loop.code, native_loop.wave64, native_loop.vgprs).unwrap();
    let st_loop = structure::structure(&p_loop).unwrap();
    assert!(matches!(
        super::emit(
            &c_valid,
            &native_loop,
            &p_loop,
            &st_loop,
            &Io::default(),
            &Resources::default()
        ),
        Err(ShaderError::Unsupported { .. })
    ));
}

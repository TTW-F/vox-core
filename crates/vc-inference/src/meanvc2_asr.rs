//! FastU2++ ONNX step for the MeanVC 2 engine.

use ort::value::TensorRef;

use crate::meanvc2_engine::{AsrOutput, MeanVc2OnnxConverter, BN_DIM, MEL_DIM};
use crate::meanvc2_support::extract_vec;

pub(crate) fn run_asr(
    converter: &mut MeanVc2OnnxConverter,
    fb: &[f32],
    rcs: usize,
) -> Result<AsrOutput, String> {
    let win = if converter.chunk_frames == 12 { 19 } else { 11 };
    let fb_ref =
        TensorRef::from_array_view(([1usize, win, MEL_DIM], fb)).map_err(|e| e.to_string())?;
    let offset = [converter.asr_offset];
    let rcs_t = [rcs as i64];
    let att = TensorRef::from_array_view(([6usize, 4, rcs, 128], converter.att_cache.as_slice()))
        .map_err(|e| e.to_string())?;
    let cnn = TensorRef::from_array_view(([6usize, 1, 256, 8], converter.cnn_cache.as_slice()))
        .map_err(|e| e.to_string())?;
    let offset_ref =
        TensorRef::from_array_view(([1usize], offset.as_slice())).map_err(|e| e.to_string())?;
    let rcs_ref =
        TensorRef::from_array_view(([1usize], rcs_t.as_slice())).map_err(|e| e.to_string())?;
    let outputs = converter
        .asr
        .run(ort::inputs![
            "fbank" => fb_ref,
            "offset" => offset_ref,
            "required_cache_size" => rcs_ref,
            "att_cache" => att,
            "cnn_cache" => cnn,
        ])
        .map_err(|e| e.to_string())?;
    let bn = outputs.get("bn").ok_or("ASR missing bn")?;
    let (_, bn_data) = bn.try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
    let count = bn_data.len() / BN_DIM;
    let mut frames = Vec::with_capacity(count);
    for i in 0..count {
        let mut frame = [0.0_f32; BN_DIM];
        frame.copy_from_slice(&bn_data[i * BN_DIM..(i + 1) * BN_DIM]);
        frames.push(frame);
    }
    let att = extract_vec(&outputs, "att_cache_out", converter.att_cache.len())?;
    let cnn = extract_vec(&outputs, "cnn_cache_out", converter.cnn_cache.len())?;
    Ok((frames, att, cnn))
}

// Baseline-profile SPS uses progressive 4:2:0 macroblocks. Only the prefix
// through the crop rectangle is needed to verify the device buffer layout.
struct Bits {
    rbsp: Vec<u8>,
    offset: usize,
}

impl Bits {
    fn read(&mut self) -> Option<u32> {
        let byte = self.rbsp.get(self.offset / 8)?;
        let bit = (byte >> (7 - self.offset % 8)) & 1;
        self.offset += 1;
        Some(u32::from(bit))
    }

    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.read()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        let mut value = 1;
        for _ in 0..zeros {
            value = (value << 1) | self.read()?;
        }
        Some(value - 1)
    }
}

pub(super) fn matches(sps: &[u8], width: u32, height: u32) -> Option<bool> {
    // Bound temporary storage even if a damaged file has a missing delimiter.
    let payload = sps.get(4..)?;
    if payload.len() > 4096 {
        return None;
    }
    let mut rbsp = Vec::with_capacity(payload.len());
    let mut zeros = 0;
    for &byte in payload {
        if zeros == 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        rbsp.push(byte);
        zeros = if byte == 0 { (zeros + 1).min(2) } else { 0 };
    }
    let mut bits = Bits { rbsp, offset: 0 };
    bits.ue()?; // SPS id
    bits.ue()?; // log2_max_frame_num_minus4
    match bits.ue()? {
        0 => {
            bits.ue()?;
        }
        1 => {
            bits.read()?;
            bits.ue()?; // signed offsets share the same codeword lengths
            bits.ue()?;
            let cycle = bits.ue()?;
            if cycle > 255 {
                return None;
            }
            for _ in 0..cycle {
                bits.ue()?;
            }
        }
        2 => {}
        _ => return None,
    }
    bits.ue()?; // max_num_ref_frames
    bits.read()?; // gaps_in_frame_num_value_allowed_flag
    let columns = bits.ue()?.checked_add(1)?;
    let rows = bits.ue()?.checked_add(1)?;
    if bits.read()? != 1 {
        return None;
    }
    bits.read()?; // direct_8x8_inference_flag
    let (mut crop_x, mut crop_y) = (0, 0);
    if bits.read()? != 0 {
        crop_x = bits.ue()?.checked_add(bits.ue()?)?.checked_mul(2)?;
        crop_y = bits.ue()?.checked_add(bits.ue()?)?.checked_mul(2)?;
    }
    Some(
        columns == width.div_ceil(16)
            && rows == height.div_ceil(16)
            && columns.checked_mul(16)?.checked_sub(crop_x)? == width
            && rows.checked_mul(16)?.checked_sub(crop_y)? == height,
    )
}

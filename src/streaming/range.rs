#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
    pub is_partial: bool,
}

impl ByteRange {
    pub fn content_length(&self) -> u64 {
        self.end - self.start + 1
    }
}

/// Parses an HTTP `Range` header for files of any size (`u64`, >2 GB supported).
pub fn parse_range_header(header_val: Option<&str>, total_size: u64) -> Result<ByteRange, u64> {
    if total_size == 0 {
        return Err(0);
    }

    let Some(raw) = header_val.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(ByteRange {
            start: 0,
            end: total_size - 1,
            is_partial: false,
        });
    };

    let spec = raw.strip_prefix("bytes=").ok_or(total_size)?;
    // Handle single range (if multi-range comma list, take first clean range)
    let first = spec.split(',').next().map(str::trim).ok_or(total_size)?;
    let (start_part, end_part) = first.split_once('-').ok_or(total_size)?;

    if start_part.is_empty() {
        // Suffix range: bytes=-<suffix_len>
        let suffix: u64 = end_part.parse().map_err(|_| total_size)?;
        if suffix == 0 {
            return Err(total_size);
        }
        let start = total_size.saturating_sub(suffix);
        return Ok(ByteRange {
            start,
            end: total_size - 1,
            is_partial: true,
        });
    }

    let start: u64 = start_part.parse().map_err(|_| total_size)?;
    if start >= total_size {
        return Err(total_size);
    }

    let end = if end_part.is_empty() {
        total_size - 1
    } else {
        let parsed_end: u64 = end_part.parse().map_err(|_| total_size)?;
        if parsed_end < start {
            return Err(total_size);
        }
        parsed_end.min(total_size - 1)
    };

    Ok(ByteRange {
        start,
        end,
        is_partial: true,
    })
}

/// Aligns a byte offset down to Telegram's MTProto `upload.getFile` chunk boundary (multiple of 4096).
pub fn align_telegram_offset(offset: u64, alignment: u64) -> u64 {
    if alignment == 0 {
        return offset;
    }
    offset - (offset % alignment)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ranges_beyond_2gb_and_4gb() {
        let file_size: u64 = 4_800_000_000; // ~4.47 GiB
        let range = parse_range_header(Some("bytes=2500000000-2501048575"), file_size).unwrap();
        assert_eq!(range.start, 2_500_000_000);
        assert_eq!(range.end, 2_501_048_575);
        assert_eq!(range.content_length(), 1_048_576);
        assert!(range.is_partial);

        let aligned = align_telegram_offset(2_500_000_000, 524_288);
        assert_eq!(aligned % 524_288, 0);
        assert!(aligned <= 2_500_000_000);
    }

    #[test]
    fn rejects_out_of_bounds_ranges_with_416_total() {
        let file_size: u64 = 3_000_000_000;
        assert_eq!(
            parse_range_header(Some("bytes=3000000000-"), file_size),
            Err(file_size)
        );
        assert_eq!(
            parse_range_header(Some("bytes=500-200"), file_size),
            Err(file_size)
        );
    }
}

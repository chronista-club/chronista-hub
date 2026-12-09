use std::collections::VecDeque;

use crate::SdkError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawSseFrame {
    pub event: String,
    pub data: String,
}

// チャンク境界がマルチバイト UTF-8 文字の途中に来ても壊れないよう、改行単位のバイト列で切り出す。
#[derive(Default)]
pub(crate) struct SseDecoder {
    buf: Vec<u8>,
    event: String,
    data_lines: Vec<String>,
    ready: VecDeque<RawSseFrame>,
}

impl SseDecoder {
    pub fn push(&mut self, chunk: &[u8]) -> Result<(), SdkError> {
        self.buf.extend_from_slice(chunk);
        while let Some(nl) = self.buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes: Vec<u8> = self.buf.drain(..=nl).collect();
            if line_bytes.last() == Some(&b'\n') {
                line_bytes.pop();
            }
            if line_bytes.last() == Some(&b'\r') {
                line_bytes.pop();
            }
            let line = std::str::from_utf8(&line_bytes)
                .map_err(|e| SdkError::Protocol(format!("invalid UTF-8 in SSE stream: {e}")))?;
            self.process_line(line);
        }
        Ok(())
    }

    pub fn finish(&mut self) -> Result<(), SdkError> {
        if !self.buf.is_empty() {
            if self.buf.last() == Some(&b'\r') {
                self.buf.pop();
            }
            let tail = std::mem::take(&mut self.buf);
            let line = std::str::from_utf8(&tail)
                .map_err(|e| SdkError::Protocol(format!("invalid UTF-8 in SSE tail: {e}")))?;
            self.process_line(line);
        }
        self.flush_event();
        Ok(())
    }

    pub fn pop_frame(&mut self) -> Option<RawSseFrame> {
        self.ready.pop_front()
    }

    fn process_line(&mut self, line: &str) {
        if line.is_empty() {
            self.flush_event();
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let (field, raw_val) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = raw_val.to_string(),
            "data" => self.data_lines.push(raw_val.to_string()),
            _ => {}
        }
    }

    fn flush_event(&mut self) {
        if self.data_lines.is_empty() {
            self.event.clear();
            return;
        }
        let event = if self.event.is_empty() {
            "message".to_string()
        } else {
            std::mem::take(&mut self.event)
        };
        let data = self.data_lines.join("\n");
        self.data_lines.clear();
        self.ready.push_back(RawSseFrame { event, data });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_utf8_split_across_chunks_crlf_and_comments() {
        let raw = b": keep-alive\r\n\r\nevent: upserted\r\ndata: {\"statusText\":\"\xe3\x83\xa9\xe3\x82\xa4\xe3\x83\x89\xe4\xb8\xad\"}\r\n\r\n";
        let mut dec = SseDecoder::default();
        // Split right inside multi-byte UTF-8 sequence for "ライド中"
        for byte in raw.chunks(3) {
            dec.push(byte).unwrap();
        }
        let frame = dec.pop_frame().expect("frame");
        assert_eq!(frame.event, "upserted");
        assert_eq!(frame.data, r#"{"statusText":"ライド中"}"#);
        assert!(dec.pop_frame().is_none());
    }

    #[test]
    fn joins_multiline_data_and_flushes_on_finish() {
        let mut dec = SseDecoder::default();
        dec.push(b"event: snapshot\ndata: {\ndata: \"presence\": []\ndata: }")
            .unwrap();
        assert!(dec.pop_frame().is_none());
        dec.finish().unwrap();
        let frame = dec.pop_frame().expect("flushed frame");
        assert_eq!(frame.event, "snapshot");
        assert_eq!(frame.data, "{\n\"presence\": []\n}");
    }
}

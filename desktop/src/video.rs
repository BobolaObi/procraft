//! Frames as an MP4 video through the system's own encoder, as the Android app's VideoWriter does
//! with MediaCodec: H.264 or HEVC, at a frame rate (a fraction of a frame a second too, each
//! frame's time exact), the bit rate four bits a pixel a second (at least a megabit). On Windows that is Media Foundation; on a Mac AVFoundation; elsewhere the
//! system's ffmpeg, the frames piped to it raw (and read back from it the same way).

use std::path::Path;

use procraft_core::FrameRate;

/// What is said where videos are made and read with ffmpeg and it isn't installed.
pub const NO_FFMPEG: &str =
    procraft_core::message!("Making and opening videos needs ffmpeg: install it from your system's packages.");

/// `bits_per_pixel` bits a pixel a second, at least a megabit.
fn bit_rate(width: u32, height: u32, bits_per_pixel: u32) -> u32 {
    width.saturating_mul(height).saturating_mul(bits_per_pixel).max(1_000_000)
}

/// The size a video of a `width` × `height` picture is made at: fitted to `max_side`, even, and
/// as large as `fits` (the encoder taking it) allows, a tenth smaller at a time.
pub fn fit(width: u32, height: u32, max_side: u32, mut fits: impl FnMut(u32, u32) -> bool) -> Option<(u32, u32)> {
    let mut scale = (max_side as f32 / width.max(height).max(1) as f32).min(1.0);
    for _ in 0..40 {
        let w = (((width as f32 * scale) as u32) / 2 * 2).max(2);
        let h = (((height as f32 * scale) as u32) / 2 * 2).max(2);
        if fits(w, h) {
            return Some((w, h));
        }
        scale *= 0.9;
    }
    None
}

/// Media Foundation's calls, unsafe as the system's COM interfaces are.
#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use std::path::Path;

    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::{GUID, HSTRING};

    use super::FrameRate;

    /// Media Foundation, started for as long as it is held.
    struct Started;

    impl Started {
        fn new() -> windows::core::Result<Started> {
            // this thread may already be in COM in another way: Media Foundation works either way
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            unsafe { MFStartup((MF_SDK_VERSION << 16) | MF_API_VERSION, MFSTARTUP_FULL)? };
            Ok(Started)
        }
    }

    impl Drop for Started {
        fn drop(&mut self) {
            let _ = unsafe { MFShutdown() };
        }
    }

    fn video_type(subtype: &GUID, width: u32, height: u32, rate: FrameRate) -> windows::core::Result<IMFMediaType> {
        let t = unsafe { MFCreateMediaType()? };
        unsafe {
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(width) << 32) | u64::from(height))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(rate.frames.max(1)) << 32) | u64::from(rate.seconds.max(1)))?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
        }
        Ok(t)
    }

    /// The least width and height a video is offered to a GPU's encoder at: a smaller one is made
    /// by the system's encoder on the processor. A GPU's encoder can take a size on and then fail
    /// to make it as the video is finished (NVIDIA's makes nothing under about 146 × 50: a small
    /// canvas's video failed with 0x80004005), and a video that small is quick to encode anyway.
    const GPU_ENCODER_FROM: u32 = 256;

    /// Whether a `width` × `height` video is offered to a GPU's encoder (see [`GPU_ENCODER_FROM`]).
    pub(super) fn gpu_encoder_for(width: u32, height: u32) -> bool {
        width >= GPU_ENCODER_FROM && height >= GPU_ENCODER_FROM
    }

    /// A writer whose encoder takes `width` × `height` frames, the stream it writes, and Media
    /// Foundation kept started while it lives.
    pub struct Writer {
        writer: IMFSinkWriter,
        stream: u32,
        width: u32,
        height: u32,
        rate: FrameRate,
        written: u64,
        _started: Started,
    }

    impl Writer {
        pub fn new(
            out: &Path,
            width: u32,
            height: u32,
            rate: FrameRate,
            hevc: bool,
            bits: u32,
            key_every: Option<u32>,
        ) -> windows::core::Result<Writer> {
            let gpu = gpu_encoder_for(width, height);
            match Self::with(out, width, height, rate, hevc, bits, key_every, gpu) {
                // no encoder on the processor takes it (HEVC may have only a GPU's): a GPU's, as before
                Err(e) if !gpu => {
                    log::info!("the processor's encoder doesn't take {width} x {height} ({e}): a GPU's may");
                    Self::with(out, width, height, rate, hevc, bits, key_every, true)
                }
                made => made,
            }
        }

        /// [`Self::new`], offered to a GPU's encoder or not (`gpu`).
        #[allow(clippy::too_many_arguments)]
        fn with(
            out: &Path,
            width: u32,
            height: u32,
            rate: FrameRate,
            hevc: bool,
            bits: u32,
            key_every: Option<u32>,
            gpu: bool,
        ) -> windows::core::Result<Writer> {
            let started = Started::new()?;
            let mut attributes = None;
            unsafe { MFCreateAttributes(&mut attributes, 1)? };
            if let Some(a) = &attributes {
                unsafe { a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, u32::from(gpu))? };
            }
            let url = HSTRING::from(out.as_os_str());
            let writer = unsafe { MFCreateSinkWriterFromURL(&url, None, attributes.as_ref())? };
            let subtype = if hevc { MFVideoFormat_HEVC } else { MFVideoFormat_H264 };
            let output = video_type(&subtype, width, height, rate)?;
            unsafe { output.SetUINT32(&MF_MT_AVG_BITRATE, super::bit_rate(width, height, bits))? };
            let stream = unsafe { writer.AddStream(&output)? };
            // the frames as 32-bit BGRX rows, top first; the writer converts them for the encoder
            let input = video_type(&MFVideoFormat_RGB32, width, height, rate)?;
            unsafe {
                input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4)?;
                // (the media type's own key frame spacing is passed over by every encoder tried)
                let mut asked = None;
                MFCreateAttributes(&mut asked, 1)?;
                match asked.filter(|_| key_every.is_some()) {
                    Some(asked) => {
                        asked.SetUINT32(&CODECAPI_AVEncMPVGOPSize, key_every.unwrap_or(0))?;
                        writer.SetInputMediaType(stream, &input, &asked).or_else(|e| {
                            log::info!("the encoder places its key frames itself: {e}");
                            writer.SetInputMediaType(stream, &input, None)
                        })?;
                    }
                    None => writer.SetInputMediaType(stream, &input, None)?,
                }
                writer.BeginWriting()?;
            }
            Ok(Writer { writer, stream, width, height, rate, written: 0, _started: started })
        }

        /// The next frame, `bgrx` rows top first (`width` × `height` × 4 bytes).
        pub fn frame(&mut self, bgrx: &[u8]) -> windows::core::Result<()> {
            let len = self.width * self.height * 4;
            let buffer = unsafe { MFCreateMemoryBuffer(len)? };
            unsafe {
                let mut data = std::ptr::null_mut();
                buffer.Lock(&mut data, None, None)?;
                let n = bgrx.len().min(len as usize);
                std::ptr::copy_nonoverlapping(bgrx.as_ptr(), data, n);
                buffer.Unlock()?;
                buffer.SetCurrentLength(len)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                // when it starts and how long it lasts, in 100 ns units
                let at = |i: u64| i64::try_from(self.rate.time_of(i, 10_000_000)).unwrap_or(i64::MAX);
                sample.SetSampleTime(at(self.written))?;
                sample.SetSampleDuration(at(self.written + 1) - at(self.written))?;
                self.writer.WriteSample(self.stream, &sample)?;
            }
            self.written += 1;
            Ok(())
        }

        pub fn finish(self) -> windows::core::Result<()> {
            unsafe { self.writer.Finalize() }
        }
    }

    /// How a decoded frame's pixels lie: its height and stride (bytes; negative, the rows bottom
    /// first), and where the picture is within it and its size (a frame may be padded).
    #[derive(Clone, Copy)]
    struct Layout {
        height: u32,
        stride: i32,
        x0: u32,
        y0: u32,
        w: u32,
        h: u32,
    }

    impl Layout {
        /// The frames of type `t`; a picture size it doesn't say is `before`'s (fitted), else the
        /// whole frame.
        fn of(t: &IMFMediaType, before: Option<&Layout>) -> windows::core::Result<Layout> {
            let size = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE)? };
            let (width, height) = ((size >> 32) as u32, (size & 0xFFFF_FFFF) as u32);
            let stride = unsafe { t.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.map_or(width as i32 * 4, |s| s as i32);
            let (mut x0, mut y0, mut w, mut h) = (0, 0, width, height);
            if let Some(b) = before {
                (x0, y0) = (b.x0.min(width), b.y0.min(height));
                (w, h) = (b.w.min(width - x0), b.h.min(height - y0));
            }
            let mut area = [0u8; 16];
            if unsafe { t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None) }.is_ok() {
                let int =
                    |at: usize| area.get(at..at + 4).and_then(|b| b.try_into().ok()).map_or(0, i32::from_le_bytes);
                let short =
                    |at: usize| area.get(at..at + 2).and_then(|b| b.try_into().ok()).map_or(0, i16::from_le_bytes);
                let (cx, cy) = (int(8), int(12));
                if cx > 0 && cy > 0 {
                    (x0, y0) = (short(2).max(0) as u32, short(6).max(0) as u32);
                    (w, h) = ((cx as u32).min(width - x0.min(width)), (cy as u32).min(height - y0.min(height)));
                }
            }
            Ok(Layout { height, stride, x0, y0, w, h })
        }
    }

    /// A video's frames read in order, from any of them on.
    pub struct Reader {
        reader: IMFSourceReader,
        layout: Layout,
        /// The frames as the decoder gives them (else as 32-bit BGRX), and how they become RGB.
        yuv: Option<super::Matrix>,
        rate: f64,
        // (last: Media Foundation stops once the reader is gone)
        _started: Started,
    }

    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    impl Reader {
        pub fn open(path: &Path) -> windows::core::Result<Reader> {
            let started = Started::new()?;
            let mut attributes = None;
            unsafe { MFCreateAttributes(&mut attributes, 1)? };
            if let Some(a) = &attributes {
                unsafe { a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)? };
            }
            let url = HSTRING::from(path.as_os_str());
            let reader = unsafe { MFCreateSourceReaderFromURL(&url, attributes.as_ref())? };
            let rate = unsafe { reader.GetNativeMediaType(VIDEO, 0)?.GetUINT64(&MF_MT_FRAME_RATE) }.unwrap_or(0);
            let rate = (rate >> 32) as f64 / (rate & 0xFFFF_FFFF) as f64;
            // out as 32-bit BGRX, the reader converting
            let layout = Self::give(&reader, &MFVideoFormat_RGB32)?;
            let mut read = Reader { reader, layout, yuv: None, rate: super::rate_or_usual(rate), _started: started };
            // but as the decoder gives them where it can: which colours a video has is known only once
            // its first frame is decoded, and that conversion goes by its height alone
            read.skims();
            Ok(read)
        }

        /// How the video's YUV becomes RGB: as the video says or, where it doesn't, as `now` (else
        /// by its height, as the reader's own conversion has it).
        fn matrix(&self, now: Option<&IMFMediaType>) -> super::Matrix {
            let native = unsafe { self.reader.GetNativeMediaType(VIDEO, 0) }.ok();
            let says = |key: &GUID| {
                let of = |t: &IMFMediaType| unsafe { t.GetUINT32(key) }.ok().filter(|v| *v != 0);
                now.and_then(of).or_else(|| native.as_ref().and_then(of)).map(|v| v as i32)
            };
            let by_height = super::Matrix::by_height(self.layout.h);
            let standard = match says(&MF_MT_YUV_MATRIX) {
                Some(m) if m == MFVideoTransferMatrix_BT709.0 => super::Standard::Bt709,
                Some(m) if m == MFVideoTransferMatrix_BT601.0 => super::Standard::Bt601,
                Some(m) if m == MFVideoTransferMatrix_BT2020_10.0 || m == MFVideoTransferMatrix_BT2020_12.0 => {
                    super::Standard::Bt2020
                }
                _ => by_height.standard,
            };
            super::Matrix { standard, full: says(&MF_MT_VIDEO_NOMINAL_RANGE) == Some(MFNominalRange_0_255.0) }
        }

        /// The frames out as `subtype` from here on, and how they lie.
        fn give(reader: &IMFSourceReader, subtype: &GUID) -> windows::core::Result<Layout> {
            unsafe {
                let wanted = MFCreateMediaType()?;
                wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                wanted.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                reader.SetCurrentMediaType(VIDEO, None, &wanted)?;
                Layout::of(&reader.GetCurrentMediaType(VIDEO)?, None)
            }
        }

        /// Before the first frame: only the frames wanted are made RGB, here, as passing the others
        /// is some six times as quick then. In the colours the video says it has; the reader's own
        /// conversion goes by its height alone. (Every video is read so from its opening on.)
        pub fn skims(&mut self) {
            if self.yuv.is_some() {
                return;
            }
            match Self::give(&self.reader, &MFVideoFormat_NV12) {
                Ok(layout) => {
                    self.layout = layout;
                    self.yuv = Some(self.matrix(None));
                }
                Err(e) => log::info!("a video's frames come converted only: {e}"),
            }
        }

        /// Frames a second, as the video says.
        pub fn rate(&self) -> f64 {
            self.rate
        }

        /// The next frame is the key frame at or before frame `i` (which the frames after it are
        /// decoded from).
        pub fn seek(&mut self, i: u32) -> windows::core::Result<()> {
            // (100 ns units; a little into the frame, which rounding may else put before it)
            let at = ((f64::from(i) + 0.1) / self.rate * 10_000_000.0) as i64;
            unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at)) }
        }

        /// When the next frame shows (seconds) and, if `wanted` says so of that, its picture; none
        /// after the last.
        pub fn frame(&mut self, wanted: impl FnOnce(f64) -> bool) -> windows::core::Result<Option<super::Read>> {
            loop {
                let (mut flags, mut sample) = (0u32, None);
                unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))? };
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(None);
                }
                // the decoder settled on a frame of its own, padded perhaps (a width not a multiple of
                // 16 comes out wider, with a longer stride): read from here on as it says
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    let now = unsafe { self.reader.GetCurrentMediaType(VIDEO)? };
                    self.layout = Layout::of(&now, Some(&self.layout))?;
                    if self.yuv.is_some() {
                        self.yuv = Some(self.matrix(Some(&now)));
                    }
                }
                let Some(sample) = sample else { continue };
                // its time in 100 ns units
                let at = unsafe { sample.GetSampleTime() }.unwrap_or(0) as f64 / 10_000_000.0;
                return Ok(Some((at, if wanted(at) { Some(self.picture(&sample)?) } else { None })));
            }
        }

        fn picture(&self, sample: &IMFSample) -> windows::core::Result<super::Picture> {
            let Layout { height, stride, x0, y0, w, h } = self.layout;
            let buffer = unsafe { sample.ConvertToContiguousBuffer()? };
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            unsafe {
                let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
                buffer.Lock(&mut data, None, Some(&mut len))?;
                let bytes = std::slice::from_raw_parts(data, len as usize);
                if let Some(matrix) = self.yuv {
                    // the light's rows, then the colour's, half as many
                    let stride = bytes.len() * 2 / 3 / (height as usize).max(1);
                    matrix.rgba(bytes, stride, height as usize, (x0 as usize, y0 as usize), &mut rgba, w as usize);
                } else {
                    for y in 0..h {
                        // a negative stride: the rows bottom first
                        let row = if stride < 0 { height - 1 - (y + y0) } else { y + y0 };
                        let start = row as usize * stride.unsigned_abs() as usize + x0 as usize * 4;
                        let (Some(src), Some(dst)) = (
                            bytes.get(start..start + w as usize * 4),
                            rgba.get_mut((y * w * 4) as usize..((y + 1) * w * 4) as usize),
                        ) else {
                            continue;
                        };
                        for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) {
                            *d = [s[2], s[1], s[0], 255];
                        }
                    }
                }
                buffer.Unlock()?;
            }
            Ok((rgba, w, h))
        }
    }
}

/// AVFoundation's writer and reader on a Mac (its encoders and decoders VideoToolbox's), in the
/// shape of the Media Foundation module's: unsafe as the system's calls are.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod system {
    use std::path::Path;
    use std::ptr::NonNull;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_av_foundation::{
        AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVAssetWriter, AVAssetWriterInput,
        AVAssetWriterInputPixelBufferAdaptor, AVAssetWriterStatus, AVFileTypeMPEG4, AVMediaTypeVideo, AVURLAsset,
        AVVideoAverageBitRateKey, AVVideoCodecKey, AVVideoCodecTypeH264, AVVideoCodecTypeHEVC,
        AVVideoColorPrimaries_ITU_R_709_2, AVVideoColorPrimariesKey, AVVideoColorPropertiesKey,
        AVVideoCompressionPropertiesKey, AVVideoHeightKey, AVVideoMaxKeyFrameIntervalKey,
        AVVideoTransferFunction_ITU_R_709_2, AVVideoTransferFunctionKey, AVVideoWidthKey,
        AVVideoYCbCrMatrix_ITU_R_709_2, AVVideoYCbCrMatrixKey,
    };
    use objc2_core_foundation::{CFRetained, CFString};
    use objc2_core_media::{CMTime, CMTimeRange, kCMTimePositiveInfinity};
    use objc2_core_video::{
        CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
        CVPixelBufferGetDataSize, CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
        CVPixelBufferLockFlags, CVPixelBufferPool, CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey,
        kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA, kCVReturnSuccess,
    };
    use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSURL};

    /// How long the encoder may take to want the next frame, or to finish the file; and the
    /// video's tracks to be found.
    const WAIT: Duration = Duration::from_secs(30);

    /// What went wrong, as the system says it, else `what`.
    fn said(error: Option<Retained<NSError>>, what: &str) -> String {
        error.map_or_else(|| what.to_owned(), |e| e.localizedDescription().to_string())
    }

    /// One of the system's names (a setting's key, a codec's), which an old system may lack.
    fn name(known: Option<&'static NSString>) -> Result<&'static NSString, String> {
        known.ok_or_else(|| "this system lacks a video setting".to_owned())
    }

    /// A Core Foundation string as the Foundation one it is the same as.
    fn bridged(s: &'static CFString) -> &'static NSString {
        // SAFETY: the two are one type to the system (toll-free bridged)
        unsafe { &*(s as *const CFString).cast::<NSString>() }
    }

    fn file_url(path: &Path) -> Result<Retained<NSURL>, String> {
        NSURL::from_file_path(path).ok_or_else(|| format!("{} isn't a file's path", path.display()))
    }

    /// Pixel buffers of 32-bit BGRA, `width` × `height` if given.
    fn bgra(size: Option<(u32, u32)>) -> Retained<NSDictionary<NSString, AnyObject>> {
        // SAFETY: the system's own constant keys, there for as long as the app runs
        let (format, width, height) =
            unsafe { (kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelBufferHeightKey) };
        let mut keys = vec![bridged(format)];
        let mut values = vec![NSNumber::new_u32(kCVPixelFormatType_32BGRA)];
        if let Some((w, h)) = size {
            keys.extend([bridged(width), bridged(height)]);
            values.extend([NSNumber::new_u32(w), NSNumber::new_u32(h)]);
        }
        let values: Vec<&AnyObject> = values.iter().map(|v| v.as_ref()).collect();
        NSDictionary::from_slices(&keys, &values)
    }

    /// A writer whose encoder takes `width` × `height` frames, its input and the adaptor its
    /// frames go in through.
    pub struct Writer {
        writer: Retained<AVAssetWriter>,
        input: Retained<AVAssetWriterInput>,
        adaptor: Retained<AVAssetWriterInputPixelBufferAdaptor>,
        width: u32,
        height: u32,
        /// The frame rate as a ratio: frame `i` shows at `i * seconds / frames`.
        frames: i32,
        seconds: i64,
        written: i64,
    }

    impl Writer {
        pub fn new(
            out: &Path,
            width: u32,
            height: u32,
            rate: super::FrameRate,
            hevc: bool,
            bits: u32,
            key_every: Option<u32>,
        ) -> Result<Writer, String> {
            // the writer won't write over a file
            let _ = std::fs::remove_file(out);
            let url = file_url(out)?;
            let frames = i32::try_from(rate.frames.max(1)).map_err(|e| e.to_string())?;
            let seconds = i64::from(rate.seconds.max(1));
            // SAFETY: the system's constant names; the settings are what a compressed video's are
            // (checked before the input is made, which would throw on ones it can't apply)
            unsafe {
                let (file, video) = (name(AVFileTypeMPEG4)?, name(AVMediaTypeVideo)?);
                let writer =
                    AVAssetWriter::assetWriterWithURL_fileType_error(&url, file).map_err(|e| said(Some(e), ""))?;
                // its index at the front, as players streaming it want
                writer.setShouldOptimizeForNetworkUse(true);
                let rate = NSNumber::new_u32(super::bit_rate(width, height, bits));
                let every = NSNumber::new_u32(key_every.unwrap_or(0));
                let keys = [name(AVVideoAverageBitRateKey)?, name(AVVideoMaxKeyFrameIntervalKey)?];
                let values: [&AnyObject; 2] = [rate.as_ref(), every.as_ref()];
                let given = if key_every.is_some() { 2 } else { 1 };
                let compression = NSDictionary::<NSString, AnyObject>::from_slices(&keys[..given], &values[..given]);
                // HD video's colours (BT.709), as players take an untagged one
                let colours = NSDictionary::from_slices(
                    &[name(AVVideoColorPrimariesKey)?, name(AVVideoTransferFunctionKey)?, name(AVVideoYCbCrMatrixKey)?],
                    &[
                        name(AVVideoColorPrimaries_ITU_R_709_2)?,
                        name(AVVideoTransferFunction_ITU_R_709_2)?,
                        name(AVVideoYCbCrMatrix_ITU_R_709_2)?,
                    ],
                );
                let codec = name(if hevc { AVVideoCodecTypeHEVC } else { AVVideoCodecTypeH264 })?;
                let (w, h) = (NSNumber::new_u32(width), NSNumber::new_u32(height));
                let settings = NSDictionary::<NSString, AnyObject>::from_slices(
                    &[
                        name(AVVideoCodecKey)?,
                        name(AVVideoWidthKey)?,
                        name(AVVideoHeightKey)?,
                        name(AVVideoCompressionPropertiesKey)?,
                        name(AVVideoColorPropertiesKey)?,
                    ],
                    &[codec.as_ref(), w.as_ref(), h.as_ref(), compression.as_ref(), colours.as_ref()],
                );
                if !writer.canApplyOutputSettings_forMediaType(Some(&settings), video) {
                    return Err("the system's encoder doesn't take this video".into());
                }
                let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(video, Some(&settings));
                input.setExpectsMediaDataInRealTime(false);
                let adaptor = AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(
                    &input,
                    Some(&bgra(Some((width, height)))),
                );
                if !writer.canAddInput(&input) {
                    return Err(said(writer.error(), "the writer takes no such video"));
                }
                writer.addInput(&input);
                if !writer.startWriting() {
                    return Err(said(writer.error(), "the writer didn't start"));
                }
                writer.startSessionAtSourceTime(CMTime::new(0, frames));
                Ok(Writer { writer, input, adaptor, width, height, frames, seconds, written: 0 })
            }
        }

        /// A pixel buffer for the next frame: one of the adaptor's, else a new one.
        fn buffer(&self) -> Result<CFRetained<CVPixelBuffer>, String> {
            let mut made: *mut CVPixelBuffer = std::ptr::null_mut();
            // SAFETY: `made` is where the buffer made goes, owned by the caller from then on
            let done = unsafe {
                match self.adaptor.pixelBufferPool() {
                    Some(pool) => CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut made)),
                    None => CVPixelBufferCreate(
                        None,
                        self.width as usize,
                        self.height as usize,
                        kCVPixelFormatType_32BGRA,
                        None,
                        NonNull::from(&mut made),
                    ),
                }
            };
            let made = NonNull::new(made).filter(|_| done == kCVReturnSuccess).ok_or("no pixel buffer for a frame")?;
            // SAFETY: made for this call, which owns it
            Ok(unsafe { CFRetained::from_raw(made) })
        }

        /// The next frame, `bgrx` rows top first (`width` × `height` × 4 bytes).
        pub fn frame(&mut self, bgrx: &[u8]) -> Result<(), String> {
            let started = Instant::now();
            // SAFETY: the writer and its input are this one's own
            while !unsafe { self.input.isReadyForMoreMediaData() } {
                if unsafe { self.writer.status() } != AVAssetWriterStatus::Writing {
                    return Err(said(unsafe { self.writer.error() }, "the writer stopped"));
                }
                if started.elapsed() > WAIT {
                    return Err("the encoder stopped taking frames".into());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            let buffer = self.buffer()?;
            // SAFETY: the buffer is locked while its rows are written, each within its row's bytes
            unsafe {
                if CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags::empty()) != kCVReturnSuccess {
                    return Err("a frame's pixel buffer can't be written".into());
                }
                let base = CVPixelBufferGetBaseAddress(&buffer).cast::<u8>();
                let stride = CVPixelBufferGetBytesPerRow(&buffer);
                let row = (self.width as usize * 4).min(CVPixelBufferGetWidth(&buffer) * 4).min(stride);
                let rows = (self.height as usize).min(CVPixelBufferGetHeight(&buffer));
                if !base.is_null() {
                    for (y, src) in bgrx.chunks(self.width as usize * 4).take(rows).enumerate() {
                        std::ptr::copy_nonoverlapping(src.as_ptr(), base.add(y * stride), row.min(src.len()));
                    }
                }
                CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags::empty());
                let at = CMTime::new(self.written * self.seconds, self.frames);
                if !self.adaptor.appendPixelBuffer_withPresentationTime(&buffer, at) {
                    return Err(said(self.writer.error(), "a frame wasn't written"));
                }
            }
            self.written += 1;
            Ok(())
        }

        pub fn finish(self) -> Result<(), String> {
            let (done, finished) = mpsc::channel();
            let handler = RcBlock::new(move || {
                let _ = done.send(());
            });
            // SAFETY: every frame's append has returned; the handler only says it is done
            unsafe {
                self.input.markAsFinished();
                self.writer.finishWritingWithCompletionHandler(&handler);
            }
            finished.recv_timeout(WAIT).map_err(|_| "the video wasn't finished in time")?;
            if unsafe { self.writer.status() } != AVAssetWriterStatus::Completed {
                return Err(said(unsafe { self.writer.error() }, "the video wasn't finished"));
            }
            Ok(())
        }
    }

    /// What a completion hands back from the thread it runs on: the system's tracks and errors
    /// may be read on any.
    struct Handed<T>(T);

    // SAFETY: see above
    unsafe impl<T> Send for Handed<T> {}

    /// The first video track of `asset`, as the system loads its tracks.
    fn video_track(asset: &AVURLAsset) -> Result<Retained<AVAssetTrack>, String> {
        let (sent, got) = mpsc::channel();
        let handler = RcBlock::new(move |tracks: *mut NSArray<AVAssetTrack>, error: *mut NSError| {
            // SAFETY: the system hands the tracks or an error, each null or alive
            let (tracks, error) = unsafe { (Retained::retain(tracks), Retained::retain(error)) };
            let _ = sent.send(Handed(tracks.ok_or_else(|| said(error, "the video's tracks can't be read"))));
        });
        // SAFETY: the system's constant name; the handler only hands on what it is given
        unsafe { asset.loadTracksWithMediaType_completionHandler(name(AVMediaTypeVideo)?, &handler) };
        let Handed(tracks) = got.recv_timeout(WAIT).map_err(|_| "the video's tracks weren't found in time")?;
        tracks?.firstObject().ok_or_else(|| "the file has no video".to_owned())
    }

    /// A decoded frame's pixels as straight RGBA rows, its width and height.
    fn rgba_of(image: &CVPixelBuffer) -> Option<(Vec<u8>, u32, u32)> {
        // SAFETY: the buffer is locked while it is read, within its own bytes
        unsafe {
            if CVPixelBufferLockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly) != kCVReturnSuccess {
                return None;
            }
            let (w, h, stride) =
                (CVPixelBufferGetWidth(image), CVPixelBufferGetHeight(image), CVPixelBufferGetBytesPerRow(image));
            let base = CVPixelBufferGetBaseAddress(image).cast::<u8>().cast_const();
            let rgba = (!base.is_null()).then(|| {
                let bytes = std::slice::from_raw_parts(base, CVPixelBufferGetDataSize(image).min(stride * h));
                let mut rgba = Vec::with_capacity(w * h * 4);
                for row in bytes.chunks(stride.max(1)).take(h) {
                    let pixels = row.get(..w * 4).unwrap_or(row);
                    rgba.extend(pixels.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, _]| [r, g, b, 255]));
                }
                rgba
            });
            CVPixelBufferUnlockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly);
            let rgba = rgba.filter(|p| p.len() == w * h * 4)?;
            Some((rgba, u32::try_from(w).ok()?, u32::try_from(h).ok()?))
        }
    }

    /// A video's frames read in order, from any of them on.
    pub struct Reader {
        asset: Retained<AVURLAsset>,
        track: Retained<AVAssetTrack>,
        rate: f64,
        reading: Option<(Retained<AVAssetReader>, Retained<AVAssetReaderTrackOutput>)>,
    }

    impl Reader {
        pub fn open(path: &Path) -> Result<Reader, String> {
            // SAFETY: the asset and its track as the system makes them
            unsafe {
                let asset = AVURLAsset::URLAssetWithURL_options(&*file_url(path)?, None);
                let track = video_track(&asset)?;
                let rate = super::rate_or_usual(f64::from(track.nominalFrameRate()));
                Ok(Reader { asset, track, rate, reading: None })
            }
        }

        /// Frames a second, as the video says.
        pub fn rate(&self) -> f64 {
            self.rate
        }

        /// The next frame is frame `i`: a reader of its own from there on (the system decodes what
        /// it needs before it).
        pub fn seek(&mut self, i: u32) -> Result<(), String> {
            self.stop();
            // SAFETY: the asset and its track as the system made them; the output's settings are a
            // pixel buffer's
            unsafe {
                let reader = AVAssetReader::assetReaderWithAsset_error(&self.asset).map_err(|e| said(Some(e), ""))?;
                if i > 0 {
                    // (a little into the frame, which rounding may else put before it)
                    let from = CMTime::with_seconds((f64::from(i) + 0.1) / self.rate, 90_000);
                    reader.setTimeRange(CMTimeRange::new(from, kCMTimePositiveInfinity));
                }
                let output = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                    &self.track,
                    Some(&bgra(None)),
                );
                output.setAlwaysCopiesSampleData(false);
                if !reader.canAddOutput(&output) {
                    return Err("the video's frames can't be read".into());
                }
                reader.addOutput(&output);
                if !reader.startReading() {
                    return Err(said(reader.error(), "the video can't be read"));
                }
                self.reading = Some((reader, output));
            }
            Ok(())
        }

        /// (what is passed costs little here: the system decodes and converts on the GPU)
        pub fn skims(&mut self) {}

        /// When the next frame shows (seconds) and, if `wanted` says so of that, its picture; none
        /// after the last.
        pub fn frame(&mut self, wanted: impl FnOnce(f64) -> bool) -> Result<Option<super::Read>, String> {
            if self.reading.is_none() {
                self.seek(0)?;
            }
            let Some((reader, output)) = &self.reading else { return Ok(None) };
            // SAFETY: the reader and its output are this one's own, reading since they were made
            unsafe {
                while let Some(sample) = output.copyNextSampleBuffer() {
                    let Some(image) = sample.image_buffer() else { continue };
                    let at = sample.presentation_time_stamp().seconds();
                    let picture =
                        if wanted(at) { Some(rgba_of(&image).ok_or("a frame's pixels can't be read")?) } else { None };
                    return Ok(Some((at, picture)));
                }
                if reader.status() == AVAssetReaderStatus::Failed {
                    return Err(said(reader.error(), "the video can't be read"));
                }
            }
            Ok(None)
        }

        fn stop(&mut self) {
            if let Some((reader, _)) = self.reading.take() {
                // SAFETY: this one's own reader
                unsafe { reader.cancelReading() };
            }
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

/// A decoded frame: straight RGBA rows, its width and height.
pub type Picture = (Vec<u8>, u32, u32);

/// When a frame shows (seconds), and its picture if it was wanted.
type Read = (f64, Option<Picture>);

/// The standards a video's colours go by.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standard {
    Bt601,
    Bt709,
    Bt2020,
}

/// How a video's YUV (a light for each pixel, a colour for each four) becomes RGB: by its standard,
/// its values the whole 0 to 255 (`full`) or 16 to 235.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Matrix {
    standard: Standard,
    full: bool,
}

/// A video that doesn't say is taken as BT.601 up to this height, as BT.709 above it, as the
/// system's own reader takes every one.
#[cfg_attr(not(windows), allow(dead_code))]
const SD_HEIGHT: u32 = 576;

#[cfg_attr(not(windows), allow(dead_code))]
impl Matrix {
    /// A video `height` pixels high that says nothing of its colours.
    fn by_height(height: u32) -> Matrix {
        Matrix { standard: if height > SD_HEIGHT { Standard::Bt709 } else { Standard::Bt601 }, full: false }
    }

    /// The picture of `out`'s size, `w` wide, whose corner is at `from` in `nv12` (rows of `stride`
    /// bytes: `height` of light, then the colour's), as RGBA into `out`.
    fn rgba(self, nv12: &[u8], stride: usize, height: usize, from: (usize, usize), out: &mut [u8], w: usize) {
        let (light, colour) = nv12.split_at((stride * height).min(nv12.len()));
        // 16 bits of fraction
        let (kr, kb) = match self.standard {
            Standard::Bt601 => (0.299, 0.114),
            Standard::Bt709 => (0.2126, 0.0722),
            Standard::Bt2020 => (0.2627, 0.0593),
        };
        let (ys, cs, black) = if self.full { (1.0, 1.0, 0) } else { (255.0 / 219.0, 255.0 / 224.0, 16) };
        let fixed = |v: f64| (v * 65536.0).round() as i32;
        let (ky, rv, bu) = (fixed(ys), fixed(2.0 * (1.0 - kr) * cs), fixed(2.0 * (1.0 - kb) * cs));
        let kg = 1.0 - kr - kb;
        let (gu, gv) = (fixed(2.0 * (1.0 - kb) * kb / kg * cs), fixed(2.0 * (1.0 - kr) * kr / kg * cs));
        for (y, row) in out.chunks_exact_mut(w.max(1) * 4).enumerate() {
            let (x0, y) = (from.0 & !1, y + from.1);
            let (Some(light), Some(colour)) = (light.get(y * stride + x0..), colour.get(y / 2 * stride + x0..)) else {
                return;
            };
            for ((two, light), uv) in row.chunks_mut(8).zip(light.chunks(2)).zip(colour.as_chunks::<2>().0) {
                let (u, v) = (i32::from(uv[0]) - 128, i32::from(uv[1]) - 128);
                let (r, g, b) = (rv * v, -gu * u - gv * v, bu * u);
                for (pixel, l) in two.as_chunks_mut::<4>().0.iter_mut().zip(light) {
                    let l = (i32::from(*l) - black) * ky + 32768;
                    let to = |c: i32| ((l + c) >> 16).clamp(0, 255) as u8;
                    *pixel = [to(r), to(g), to(b), 255];
                }
            }
        }
    }
}

/// `rate` frames a second, or a time-lapse's where a video doesn't say.
fn rate_or_usual(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 { rate } else { f64::from(procraft_core::TIME_LAPSE_FPS) }
}

#[cfg(not(any(windows, target_os = "macos")))]
use ffmpeg::Reader as SystemReader;
#[cfg(any(windows, target_os = "macos"))]
use system::Reader as SystemReader;

/// A video's frames read in order with their numbers, from any of them on.
pub struct Reader {
    reader: SystemReader,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Reader, String> {
        Ok(Reader { reader: SystemReader::open(path).map_err(|e| e.to_string())? })
    }

    /// The next frame is frame `i`, or on Windows the key frame before it: the frames between are
    /// decoded on the way anyway.
    pub fn seek(&mut self, i: u32) -> Result<(), String> {
        self.reader.seek(i).map_err(|e| e.to_string())
    }

    /// Whether [`Self::seek`] gives the frame asked for first, none of those before it.
    pub const SEEKS_EXACTLY: bool = !cfg!(windows);

    /// Before the first frame: many will be passed and few wanted.
    pub fn skims(&mut self) {
        self.reader.skims();
    }

    /// The next frame's number (by when it shows) and, if `wanted` says so of it, its picture; none
    /// after the last.
    pub fn frame(&mut self, wanted: impl FnOnce(u32) -> bool) -> Result<Option<(u32, Option<Picture>)>, String> {
        let rate = self.reader.rate();
        let number = |at: f64| (at * rate).round().max(0.0) as u32;
        let read = self.reader.frame(|at| wanted(number(at))).map_err(|e| e.to_string())?;
        Ok(read.map(|(at, picture)| (number(at), picture)))
    }
}

/// The frames of the video at `path`, each as straight RGBA rows (`width`, `height`) to `each`
/// with when it shows (seconds), until `each` says to stop (false); how many it was given.
pub fn read_frames(path: &Path, mut each: impl FnMut(Vec<u8>, u32, u32, f64) -> bool) -> Result<u32, String> {
    let mut reader = SystemReader::open(path).map_err(|e| e.to_string())?;
    let mut frames = 0;
    while let Some((at, Some((rgba, w, h)))) = reader.frame(|_| true).map_err(|e| e.to_string())? {
        frames += 1;
        if !each(rgba, w, h, at) {
            break;
        }
    }
    Ok(frames)
}

#[allow(clippy::too_many_arguments)]
/// `count` frames as an MP4 at `out`, H.264 (or HEVC) at `fps` frames a second (to a thousandth),
/// the picture `width` × `height` fitted to `max_side`; `frame(i, w, h)` gives frame `i` as
/// straight RGBA rows of `w` × `h`. A key frame every `key_every` frames at most, for a video dragged
/// through later (none: as the encoder has it). Returns the size it was made at.
pub fn write_mp4(
    out: &Path,
    width: u32,
    height: u32,
    max_side: u32,
    fps: f32,
    hevc: bool,
    bits_per_pixel: u32,
    key_every: Option<u32>,
    count: usize,
    frame: impl Fn(usize, u32, u32) -> Option<Vec<u8>>,
) -> Result<(u32, u32), String> {
    let made = write_mp4_whole(out, width, height, max_side, fps, hevc, bits_per_pixel, key_every, count, frame);
    if made.is_err() {
        let _ = std::fs::remove_file(out);
    }
    made
}

#[allow(clippy::too_many_arguments)]
fn write_mp4_whole(
    out: &Path,
    width: u32,
    height: u32,
    max_side: u32,
    fps: f32,
    hevc: bool,
    bits_per_pixel: u32,
    key_every: Option<u32>,
    count: usize,
    frame: impl Fn(usize, u32, u32) -> Option<Vec<u8>>,
) -> Result<(u32, u32), String> {
    let rate = procraft_core::frame_rate(fps);
    #[cfg(any(windows, target_os = "macos"))]
    {
        let _ = std::fs::remove_file(out);
        // the largest size the encoder takes
        let mut writer = None;
        fit(width, height, max_side, |w, h| {
            match system::Writer::new(out, w, h, rate, hevc, bits_per_pixel, key_every) {
                Ok(made) => {
                    writer = Some((made, w, h));
                    true
                }
                Err(e) => {
                    log::info!("the encoder doesn't take {w} x {h}: {e}");
                    false
                }
            }
        });
        let Some((mut writer, w, h)) = writer else {
            return Err("no encoder takes this video".into());
        };
        for i in 0..count {
            let rgba = frame(i, w, h).ok_or("a frame couldn't be drawn")?;
            let bgrx: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [b, g, r, 255]).collect();
            writer.frame(&bgrx).map_err(|e| e.to_string())?;
        }
        writer.finish().map_err(|e| e.to_string())?;
        Ok((w, h))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let (w, h) = fit(width, height, max_side, |_, _| true).ok_or("no size fits")?;
        ffmpeg::write(out, w, h, rate, hevc, bit_rate(w, h, bits_per_pixel), key_every, count, frame)?;
        Ok((w, h))
    }
}

/// The system's ffmpeg, where the system has no encoder of its own to call: frames piped to it as
/// raw RGBA, and read back from it the same way.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
mod ffmpeg {
    use std::io::{ErrorKind, Read, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Child, ChildStdout, Command, Stdio};

    /// ffmpeg (or ffprobe) to run, its output to read; [`super::NO_FFMPEG`] if it isn't there.
    fn run(program: &str) -> Command {
        let mut c = Command::new(program);
        c.arg("-v").arg("error");
        c
    }

    fn missing(e: &std::io::Error) -> String {
        if e.kind() == ErrorKind::NotFound { super::NO_FFMPEG.to_owned() } else { e.to_string() }
    }

    /// An encoder: what goes before the input (a device to open), the encoder, and the filter
    /// taking the frames onto the GPU.
    type Encoder = (&'static [&'static str], &'static str, &'static str);

    /// The encoders tried in turn, the GPU's first (NVIDIA's, then VAAPI's for AMD and Intel, then
    /// Vulkan's), the codec's software one last.
    fn encoders(hevc: bool) -> Vec<Encoder> {
        vec![
            (&[], if hevc { "hevc_nvenc" } else { "h264_nvenc" }, "format=yuv420p"),
            (
                &["-vaapi_device", "/dev/dri/renderD128"],
                if hevc { "hevc_vaapi" } else { "h264_vaapi" },
                "format=nv12,hwupload",
            ),
            (
                &["-init_hw_device", "vulkan=gpu", "-filter_hw_device", "gpu"],
                if hevc { "hevc_vulkan" } else { "h264_vulkan" },
                "format=nv12,hwupload",
            ),
            // the codec's first encoder there is (libx264, libx265 or another)
            (&[], if hevc { "hevc" } else { "h264" }, "format=yuv420p"),
        ]
    }

    /// The first of [`encoders`] that makes a video `width` × `height` here (each tried once on a
    /// moment of test picture, what was found kept for the size).
    fn encoder(hevc: bool, width: u32, height: u32) -> Encoder {
        /// The encoder found for a codec (HEVC or not) and size.
        type Found = ((bool, u32, u32), usize);
        static FOUND: std::sync::Mutex<Vec<Found>> = std::sync::Mutex::new(Vec::new());
        let all = encoders(hevc);
        let software = all.len() - 1;
        let key = (hevc, width, height);
        let known = FOUND.lock().ok().and_then(|f| f.iter().find(|(k, _)| *k == key).map(|(_, i)| *i));
        let i = known.unwrap_or_else(|| {
            let works = |(device, codec, filter): &Encoder| {
                run("ffmpeg")
                    .args(*device)
                    .args(["-f", "lavfi", "-i", &format!("color=size={width}x{height}:rate=30"), "-frames:v", "2"])
                    .args(["-vf", filter, "-c:v", codec, "-f", "null", "-"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            };
            let i = all.iter().position(works).unwrap_or(software);
            if let Ok(mut f) = FOUND.lock() {
                f.push((key, i));
            }
            i
        });
        all.get(i).or(all.last()).copied().unwrap_or((&[], "h264", "format=yuv420p"))
    }

    /// `count` frames of `width` × `height` (even) as an MP4 at `out`: H.264, or HEVC, at `rate` and
    /// `bit_rate` bits a second; `frame(i, w, h)` gives frame `i` as straight RGBA rows.
    #[allow(clippy::too_many_arguments)]
    pub fn write(
        out: &Path,
        width: u32,
        height: u32,
        rate: super::FrameRate,
        hevc: bool,
        bit_rate: u32,
        key_every: Option<u32>,
        count: usize,
        frame: impl Fn(usize, u32, u32) -> Option<Vec<u8>>,
    ) -> Result<(), String> {
        let _ = std::fs::remove_file(out);
        // on the GPU where it can be
        let (device, codec, filter) = encoder(hevc, width, height);
        log::info!("making a {width} x {height} video with {codec}");
        let mut child = run("ffmpeg")
            .args(["-hide_banner", "-nostats", "-loglevel", "error"])
            .args(device)
            .args(["-y", "-f", "rawvideo", "-pix_fmt", "rgba"])
            .args(["-s", &format!("{width}x{height}"), "-r", &format!("{}/{}", rate.frames, rate.seconds), "-i", "-"])
            .args(["-vf", filter, "-c:v", codec])
            .args(["-b:v", &bit_rate.to_string(), "-movflags", "+faststart"])
            .args(key_every.map_or(vec![], |every| vec!["-g".to_owned(), every.to_string()]))
            .args(if hevc { &["-tag:v", "hvc1"][..] } else { &[][..] })
            .arg(out)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| missing(&e))?;
        let fed = (|| {
            let mut input = child.stdin.take().ok_or("ffmpeg took no input")?;
            for i in 0..count {
                let rgba = frame(i, width, height).ok_or("a frame couldn't be drawn")?;
                input.write_all(&rgba).map_err(|e| e.to_string())?;
            }
            Ok::<(), String>(())
        })();
        // its input closed (dropped above), it finishes the file
        let done = child.wait_with_output().map_err(|e| e.to_string())?;
        // (a frame that couldn't be drawn: the short video ffmpeg ended goes)
        if let Err(e) = fed {
            let _ = std::fs::remove_file(out);
            return Err(e);
        }
        if !done.status.success() {
            let _ = std::fs::remove_file(out);
            return Err(format!("ffmpeg: {}", String::from_utf8_lossy(&done.stderr).trim()));
        }
        Ok(())
    }

    /// A video's frames read in order, from any of them on.
    pub struct Reader {
        path: PathBuf,
        width: u32,
        height: u32,
        rate: f64,
        /// ffmpeg giving the frames, and the number of the next.
        reading: Option<(Child, ChildStdout)>,
        next: u32,
    }

    impl Reader {
        pub fn open(path: &Path) -> Result<Reader, String> {
            let probe = run("ffprobe")
                .args(["-select_streams", "v:0", "-show_entries", "stream=width,height,avg_frame_rate"])
                .args(["-of", "csv=p=0"])
                .arg(path)
                .output()
                .map_err(|e| missing(&e))?;
            let text = String::from_utf8_lossy(&probe.stdout);
            let mut fields = text.trim().split(',');
            let mut number = || fields.next().map(str::trim).unwrap_or("");
            let (width, height): (u32, u32) =
                (number().parse().map_err(|_| "no video size")?, number().parse().map_err(|_| "no video size")?);
            let rate = number();
            let (n, d) = rate.split_once('/').unwrap_or((rate, "1"));
            let rate = super::rate_or_usual(n.parse::<f64>().unwrap_or(0.0) / d.parse::<f64>().unwrap_or(1.0));
            Ok(Reader { path: path.to_owned(), width, height, rate, reading: None, next: 0 })
        }

        /// Frames a second, as the video says.
        pub fn rate(&self) -> f64 {
            self.rate
        }

        /// The next frame is frame `i`: an ffmpeg of its own from there on (it decodes what it
        /// needs before it).
        pub fn seek(&mut self, i: u32) -> Result<(), String> {
            self.stop();
            let mut c = run("ffmpeg");
            if i > 0 {
                // (it gives the frames from this moment on: half a frame before, which rounding
                // can't put after it)
                c.args(["-ss", &format!("{:.6}", (f64::from(i) - 0.5) / self.rate)]);
            }
            let mut child = c
                .arg("-i")
                .arg(&self.path)
                .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| missing(&e))?;
            let output = child.stdout.take().ok_or("ffmpeg gave no output")?;
            self.reading = Some((child, output));
            self.next = i;
            Ok(())
        }

        /// (ffmpeg hands over every frame converted)
        pub fn skims(&mut self) {}

        /// When the next frame shows (seconds) and, if `wanted` says so of that, its picture; none
        /// after the last.
        pub fn frame(&mut self, wanted: impl FnOnce(f64) -> bool) -> Result<Option<super::Read>, String> {
            if self.reading.is_none() {
                self.seek(0)?;
            }
            let Some((_, output)) = &mut self.reading else { return Ok(None) };
            let mut rgba = vec![0u8; self.width as usize * self.height as usize * 4];
            match output.read_exact(&mut rgba) {
                Ok(()) => {
                    let at = f64::from(self.next) / self.rate;
                    self.next += 1;
                    Ok(Some((at, wanted(at).then_some((rgba, self.width, self.height)))))
                }
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => Ok(None),
                Err(e) => Err(e.to_string()),
            }
        }

        fn stop(&mut self) {
            if let Some((mut child, output)) = self.reading.take() {
                drop(output);
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            self.stop();
        }
    }

    /// The video at `path` frame by frame, as [`super::read_frames`] reads it.
    #[cfg(test)]
    fn read(path: &Path, each: &mut dyn FnMut(Vec<u8>, u32, u32, f64) -> bool) -> Result<u32, String> {
        let mut reader = Reader::open(path)?;
        let mut count = 0;
        while let Some((at, Some((rgba, w, h)))) = reader.frame(|_| true)? {
            count += 1;
            if !each(rgba, w, h, at) {
                break;
            }
        }
        Ok(count)
    }

    #[cfg(test)]
    mod tests {
        /// The encoder picked for a time-lapse video here (the GPU's where there is one).
        #[test]
        #[ignore = "says which encoder this machine has"]
        fn the_gpus_encoder_is_picked_where_there_is_one() {
            for hevc in [false, true] {
                eprintln!("{}", super::encoder(hevc, 672, 1102).1);
            }
        }

        /// A tenth of a frame a second, as ffmpeg is told it (a ratio): each frame shows ten seconds.
        #[test]
        fn a_slow_video_made_by_ffmpeg_shows_each_frame_ten_seconds() {
            let dir = std::env::temp_dir().join(format!("procraft-ffmpeg-slow-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let out = dir.join("slow.mp4");
            let rate = procraft_core::frame_rate(0.1);
            let made = super::write(&out, 64, 48, rate, false, 1_000_000, None, 3, |i, w, h| {
                Some([(i * 80) as u8, 90, 200, 255].repeat(w as usize * h as usize))
            });
            match made {
                Err(e) if e == super::super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
                other => other.unwrap(),
            }
            let mut times = Vec::new();
            let count = super::read(&out, &mut |_, _, _, at| {
                times.push(at);
                true
            });
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(count.unwrap(), 3);
            assert_eq!(times, [0.0, 10.0, 20.0]);
        }

        /// Read from a frame part way on, that frame comes first, by its picture and its time.
        #[test]
        fn a_video_read_by_ffmpeg_from_a_frame_on_begins_with_it() {
            use crate::timelapse::scrub_tests::{number_of, numbered};
            let dir = std::env::temp_dir().join(format!("procraft-ffmpeg-seek-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let out = dir.join("seek.mp4");
            let rate = procraft_core::frame_rate(30.0);
            let made = super::write(&out, 320, 256, rate, false, 1_000_000, None, 90, |i, w, h| {
                Some(numbered(i as u32, w, h))
            });
            match made {
                Err(e) if e == super::super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
                other => other.unwrap(),
            }
            let mut reader = super::Reader::open(&out).unwrap();
            for i in [47, 0, 89, 30, 1] {
                reader.seek(i).unwrap();
                for i in i..(i + 2).min(90) {
                    let (at, picture) = reader.frame(|_| true).unwrap().unwrap();
                    let (rgba, w, h) = picture.unwrap();
                    assert_eq!((number_of(&rgba, w, h), (at * 30.0).round() as u32), (i, i));
                }
            }
            drop(reader);
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn frames_made_into_a_video_by_ffmpeg_come_back() {
            let dir = std::env::temp_dir().join(format!("procraft-ffmpeg-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let out = dir.join("made.mp4");
            // six frames, each a flat colour
            let colour = |i: usize| [(i * 40) as u8, 200 - (i * 30) as u8, 90, 255];
            let rate = procraft_core::frame_rate(6.0);
            let made = super::write(&out, 64, 48, rate, false, 1_000_000, None, 6, |i, w, h| {
                Some(colour(i).repeat(w as usize * h as usize))
            });
            match made {
                Err(e) if e == super::super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
                other => other.unwrap(),
            }
            let mut frames = Vec::new();
            let count = super::read(&out, &mut |rgba, w, h, at| {
                frames.push((rgba, w, h, at));
                true
            })
            .unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(count, 6);
            for (i, (rgba, w, h, at)) in frames.iter().enumerate() {
                assert_eq!((*w, *h), (64, 48));
                assert!((at - i as f64 / 6.0).abs() < 1e-6);
                // the middle pixel near its colour (the video's own rounding and colour subsampling)
                let mid = ((24 * 64 + 32) * 4) as usize;
                let want = colour(i);
                assert!(
                    (0..3).all(|c| (i32::from(rgba[mid + c]) - i32::from(want[c])).abs() <= 6),
                    "{i}: {:?}",
                    &rgba[mid..mid + 4]
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// A video is read in the colours it says it has: its standard and its range, not those its
    /// height is taken for, whether its frames are skimmed or not. (BT.2020 is left out: the system's
    /// H.264 decoder doesn't tell of it. Its rule has a test of its own below.)
    #[cfg(windows)]
    #[test]
    fn a_video_s_colours_are_read_as_it_says_they_are() {
        let dir = std::env::temp_dir().join(format!("procraft-video-colours-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut wrong = Vec::new();
        for (size, standard, range) in [
            ("640x360", "bt709", "tv"),
            ("640x360", "smpte170m", "tv"),
            ("640x360", "bt709", "pc"),
            ("640x360", "smpte170m", "pc"),
            ("1280x720", "smpte170m", "tv"),
            ("1280x720", "bt709", "tv"),
        ] {
            let out = dir.join(format!("{size}-{standard}-{range}.mp4"));
            let filter = format!("format=gbrp,scale=out_color_matrix={standard}:out_range={range},format=yuv420p");
            let made = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c=0xC83C1E:size={size}:rate=30")])
                .args(["-vf", &filter, "-frames:v", "4", "-colorspace", standard, "-color_range", range])
                .args(["-c:v", "libx264", "-qp", "4"])
                .arg(&out)
                .status();
            if !made.is_ok_and(|s| s.success()) {
                eprintln!("skipped: no ffmpeg that makes it");
                break;
            }
            for skims in [false, true] {
                let mut reader = super::SystemReader::open(&out).unwrap();
                if skims {
                    reader.skims();
                }
                let (_, picture) = reader.frame(|_| true).unwrap().unwrap();
                let (rgba, w, h) = picture.unwrap();
                let mid = ((h / 2 * w + w / 2) * 4) as usize;
                let got = &rgba[mid..mid + 3];
                println!("{size} {standard} {range}, skimmed {skims}: {got:?}");
                if got.iter().zip([200i32, 60, 30]).any(|(g, want)| (i32::from(*g) - want).abs() > 4) {
                    wrong.push(format!("{size} {standard} {range}, skimmed {skims}: {got:?}"));
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(wrong.is_empty(), "not 200, 60, 30: {wrong:#?}");
    }

    /// A colour made YUV by each standard, in the whole range and the usual one, comes back as it was.
    #[test]
    fn each_standard_s_yuv_comes_back_as_the_colour_it_was_made_of() {
        use super::{Matrix, Standard};
        let (r, g, b) = (200.0_f64, 60.0, 30.0);
        for (standard, kr, kb) in
            [(Standard::Bt601, 0.299, 0.114), (Standard::Bt709, 0.2126, 0.0722), (Standard::Bt2020, 0.2627, 0.0593)]
        {
            for full in [false, true] {
                let light = kr * r + (1.0 - kr - kb) * g + kb * b;
                let (u, v) = ((b - light) / (2.0 * (1.0 - kb)), (r - light) / (2.0 * (1.0 - kr)));
                let (ys, cs, black) = if full { (1.0, 1.0, 0.0) } else { (219.0 / 255.0, 224.0 / 255.0, 16.0) };
                let byte = |v: f64| v.round() as u8;
                let (y, u, v) = (byte(black + light * ys), byte(128.0 + u * cs), byte(128.0 + v * cs));
                let mut out = [0u8; 16];
                Matrix { standard, full }.rgba(&[y, y, y, y, u, v], 2, 2, (0, 0), &mut out, 2);
                for pixel in out.as_chunks::<4>().0 {
                    let off = pixel.iter().zip([200i32, 60, 30, 255]).map(|(g, w)| (i32::from(*g) - w).abs()).max();
                    assert!(off.unwrap() <= 2, "{standard:?}, whole range {full}: {pixel:?}");
                }
            }
        }
    }

    /// A video one of whose frames can't be drawn leaves nothing where it was going (the encoder had
    /// ended a short video there, which looked made).
    #[test]
    fn a_video_that_fails_part_way_leaves_nothing() {
        let dir = std::env::temp_dir().join(format!("procraft-failed-video-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("failed.mp4");
        let (w, h) = (64u32, 64u32);
        let made = super::write_mp4(&out, w, h, w, 30.0, false, 4, None, 6, |i, w, h| {
            (i < 3).then(|| (0..w * h).flat_map(|_| [128u8, 128, 128, 255]).collect())
        });
        let left = out.exists();
        let _ = std::fs::remove_dir_all(&dir);
        match made {
            Err(e) if e == super::NO_FFMPEG => eprintln!("skipped: no ffmpeg"),
            Err(_) => assert!(!left, "a video cut short was left"),
            Ok(size) => panic!("made with a frame missing: {size:?}"),
        }
    }

    /// A video whose width the encoder pads (850: even, not a multiple of 16) comes back as it was
    /// made, each row in its place: an edge down the middle stays straight, not slanted.
    #[test]
    fn a_video_of_a_width_the_encoder_pads_comes_back_unslanted() {
        let dir = std::env::temp_dir().join(format!("procraft-padded-video-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("padded.mp4");
        let (w, h) = (850u32, 480u32);
        let made = super::write_mp4(&out, w, h, w, 30.0, false, 4, None, 3, |_, w, h| {
            Some(
                (0..w * h).flat_map(|i| if i % w < w / 2 { [20, 20, 20, 255] } else { [235, 235, 235, 255] }).collect(),
            )
        });
        match made {
            Err(e) if e == super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
            other => assert_eq!(other.unwrap(), (w, h)),
        }
        let mut edges = Vec::new();
        let mut sizes = Vec::new();
        let count = super::read_frames(&out, |rgba, fw, fh, _| {
            sizes.push((fw, fh));
            // each row's edge: its first light pixel
            for row in rgba.chunks(fw as usize * 4).take(fh as usize) {
                edges.push(row.chunks(4).position(|p| p[1] > 128).unwrap_or(usize::MAX));
            }
            true
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(count.unwrap(), 3);
        assert!(sizes.iter().all(|&s| s == (w, h)), "{sizes:?}");
        let (least, most) = (edges.iter().min().copied().unwrap(), edges.iter().max().copied().unwrap());
        assert!(most - least <= 4 && least.abs_diff(w as usize / 2) <= 4, "edges from {least} to {most}");
    }

    /// Videos too small for a GPU's encoder are made on the processor (NVIDIA's made nothing of a
    /// 64 × 48 one, see `a_slow_video_shows_each_frame_ten_seconds`); the sizes exports are usually
    /// made at may go to a GPU's.
    #[cfg(windows)]
    #[test]
    fn small_videos_are_made_by_the_processor_s_encoder() {
        use super::system::gpu_encoder_for;
        for (w, h) in [(64, 48), (146, 50), (200, 200), (255, 1080), (1920, 254), (4096, 64)] {
            assert!(!gpu_encoder_for(w, h), "{w} x {h}");
        }
        for (w, h) in [(256, 256), (850, 480), (1280, 720), (1920, 1080), (4096, 2304)] {
            assert!(gpu_encoder_for(w, h), "{w} x {h}");
        }
    }

    /// Frames at a tenth of a frame a second through the system's writer: each shows for ten
    /// seconds, its time exact.
    #[test]
    fn a_slow_video_shows_each_frame_ten_seconds() {
        let dir = std::env::temp_dir().join(format!("procraft-slow-video-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("slow.mp4");
        let made = super::write_mp4(&out, 64, 48, 64, 0.1, false, 4, None, 3, |i, w, h| {
            Some([(i * 80) as u8, 90, 200, 255].repeat(w as usize * h as usize))
        });
        match made {
            Err(e) if e == super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
            other => assert_eq!(other.unwrap(), (64, 48)),
        }
        let mut times = Vec::new();
        let count = super::read_frames(&out, |_, _, _, at| {
            times.push(at);
            true
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(count.unwrap(), 3);
        for (i, at) in times.iter().enumerate() {
            assert!((at - 10.0 * i as f64).abs() < 1e-3, "frame {i} at {at}");
        }
    }

    /// A video skimmed (only the frames wanted made RGB, by [`super::Matrix`]) shows the colours it
    /// does played, so a drag's end changes none: at heights on both sides of where the system's
    /// reader takes other colours (576), made by the processor's encoder (those under 256 wide or
    /// high) and by a GPU's, H.264 and HEVC.
    #[test]
    fn a_video_skimmed_shows_the_colours_it_does_played() {
        let dir = std::env::temp_dir().join(format!("procraft-skimmed-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("skimmed.mp4");
        let colours = [[250, 250, 250], [8, 8, 8], [220, 40, 40], [40, 190, 60], [50, 70, 220], [230, 200, 40]];
        let sizes = [(240u32, 200u32), (240, 576), (240, 578), (320, 256), (850, 576), (850, 578), (1280, 960)];
        for (w, h, hevc) in sizes.into_iter().flat_map(|(w, h)| [(w, h, false), (w, h, true)]) {
            let made = super::write_mp4(&out, w, h, w.max(h), 30.0, hevc, 4, Some(30), 3, |_, w, h| {
                Some((0..w * h).flat_map(|n| colours[(n % w * 6 / w) as usize]).collect::<Vec<u8>>())
                    .map(|rgb| rgb.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect())
            });
            match made {
                Err(e) if e == super::NO_FFMPEG => return eprintln!("skipped: no ffmpeg"),
                Err(e) if hevc => {
                    eprintln!("no HEVC encoder here: {e}");
                    continue;
                }
                other => assert_eq!(other.unwrap(), (w, h)),
            }
            let first = |skims: bool| {
                let mut reader = super::Reader::open(&out).unwrap();
                if skims {
                    reader.skims();
                }
                reader.frame(|_| true).unwrap().unwrap().1.unwrap()
            };
            let (played, skimmed) = (first(false), first(true));
            assert_eq!((played.1, played.2), (skimmed.1, skimmed.2));
            let mut off = Vec::new();
            for bar in 0..6 {
                let at = ((h / 2 * w + (bar * 2 + 1) * w / 12) * 4) as usize;
                off.push((&played.0[at..at + 3], &skimmed.0[at..at + 3]));
            }
            assert!(
                off.iter().all(|(a, b)| a.iter().zip(*b).all(|(a, b)| a.abs_diff(*b) <= 3)),
                "{w} x {h}, HEVC {hevc}: {off:?}"
            );
            // and those it was made of, but for what the encoder loses
            let near =
                |(got, made): (&(&[u8], &[u8]), &[u8; 3])| got.1.iter().zip(made).all(|(a, b)| a.abs_diff(*b) <= 16);
            assert!(off.iter().zip(&colours).all(near), "{w} x {h}, HEVC {hevc}, made of {colours:?}: {off:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

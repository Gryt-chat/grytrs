//! `bannerCrop.ts`'s `isStillPicture`: which uploads get cropped at all.

/// `isStillPicture`: PNG, JPEG and still WebP get cropped. `head` is the file's
/// first 21 bytes or fewer. `File.type` arrives lowercased, so this lowercases too.
pub fn is_still_picture(mime: &str, head: &[u8]) -> bool {
    let mime = mime.to_ascii_lowercase();
    if mime == "image/png" || mime == "image/jpeg" {
        return true;
    }
    if mime != "image/webp" {
        return false;
    }
    // Only VP8X can be animated, and it says so in its flags.
    head.get(12..16) != Some(b"VP8X") || head.get(20).copied().unwrap_or(0) & 0x02 == 0
}

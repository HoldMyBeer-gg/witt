//! Radar as it is scanned: the NEXRAD real-time bucket, where each
//! volume arrives in chunks a few seconds apart instead of as one file
//! once the volume is done. The lowest sweep is the first one scanned,
//! so it is ready about half a minute into a volume.

use crate::radar::Polar;

/// The real-time bucket.
const BUCKET: &str = "https://unidata-nexrad-level2-chunks.s3.amazonaws.com";

/// A station's volumes go round from 1 to this, one directory each.
pub const VOLUMES: u32 = 999;

/// One chunk of a volume, as a listing names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    pub key: String,
    /// Where it comes in the volume, from 1.
    pub seq: u32,
    /// When it reached the bucket, in seconds since 1970.
    pub uploaded: i64,
    /// The last chunk of its volume.
    pub last: bool,
}

/// The address that lists the chunks of one volume.
pub fn volume_url(station: &str, volume: u32, max_keys: u32) -> String {
    format!("{BUCKET}/?list-type=2&prefix={station}/{volume}/&max-keys={max_keys}")
}

/// The address of one chunk.
pub fn chunk_url(key: &str) -> String {
    crate::radar::file_url_at(BUCKET, key)
}

/// `2026-12-10T15:39:12.000Z` in seconds since 1970.
fn bucket_time(stamp: &str) -> Option<i64> {
    let num = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, s) = (num(11..13)?, num(14..16)?, num(17..19)?);
    Some(crate::radar::days_from_civil(y, mo, d) * 86_400 + h * 3_600 + mi * 60 + s)
}

/// A chunk's name, `20261210-153910-001-S`: the scan it belongs to, its
/// place in the volume, and whether it ends the volume.
fn chunk_name(key: &str) -> Option<(&str, u32, bool)> {
    let name = key.rsplit('/').next()?;
    let mut parts = name.split('-');
    let (day, time, seq, kind) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let digits =
        |part: &str, len: usize| part.len() == len && part.bytes().all(|b| b.is_ascii_digit());
    if !(digits(day, 8) && digits(time, 6)) || parts.next().is_some() {
        return None;
    }
    let seq = seq.parse().ok()?;
    let last = match kind {
        "E" => true,
        "S" | "I" => false,
        _ => return None,
    };
    Some((name.get(..15)?, seq, last))
}

/// The chunks in a listing of one volume, in order. A directory can
/// still hold chunks of an older scan; only the newest scan's are kept.
pub fn chunks_in(listing_xml: &str) -> Vec<Chunk> {
    let mut found: Vec<(&str, Chunk)> = listing_xml
        .split("<Contents>")
        .skip(1)
        .filter_map(|entry| {
            let field = |tag: &str| {
                let open = format!("<{tag}>");
                let rest = entry.split(open.as_str()).nth(1)?;
                rest.split(&format!("</{tag}>")).next()
            };
            let key = field("Key")?;
            let (scan, seq, last) = chunk_name(key)?;
            let uploaded = bucket_time(field("LastModified")?)?;
            let chunk = Chunk {
                key: key.to_string(),
                seq,
                uploaded,
                last,
            };
            Some((scan, chunk))
        })
        .collect();
    let Some(newest) = found.iter().map(|(scan, _)| *scan).max() else {
        return Vec::new();
    };
    found.retain(|(scan, _)| *scan == newest);
    let mut chunks: Vec<Chunk> = found.into_iter().map(|(_, chunk)| chunk).collect();
    chunks.sort_by_key(|c| c.seq);
    chunks
}

/// The volume before `volume`, going round.
pub fn previous(volume: u32) -> u32 {
    if volume <= 1 {
        VOLUMES
    } else {
        volume - 1
    }
}

/// The volume after `volume`, going round.
pub fn next(volume: u32) -> u32 {
    volume % VOLUMES + 1
}

/// The volume uploaded to last. `probe` says when a volume's first chunk
/// arrived, or None for an empty one. With a `hint`, the volume found
/// last time, it walks on from there; without one, or when the hint is
/// empty, it searches all of them.
pub fn latest_volume(
    hint: Option<u32>,
    mut probe: impl FnMut(u32) -> Result<Option<i64>, String>,
) -> Result<Option<u32>, String> {
    if let Some(hint) = hint.filter(|h| (1..=VOLUMES).contains(h)) {
        if let Some(mut at) = probe(hint)? {
            let mut volume = hint;
            for _ in 0..VOLUMES {
                match probe(next(volume))? {
                    Some(then) if then > at => (volume, at) = (next(volume), then),
                    _ => break,
                }
            }
            return Ok(Some(volume));
        }
    }
    search(&mut probe)
}

/// The newest of all the volumes, in a dozen or so listings. The volumes
/// rise in time going round, with at most one run of empty ones: after
/// the newest come any not yet used, then the oldest. So from any volume
/// that has something, those at least as new as it run on round to the
/// newest, and the end of that run is found by halving.
fn search(
    probe: &mut impl FnMut(u32) -> Result<Option<i64>, String>,
) -> Result<Option<u32>, String> {
    let count = VOLUMES as usize;
    // element i is volume i + 1
    let mut at = |i: usize| probe(i as u32 + 1);
    let Some((anchor, anchor_at)) = populated(count, &mut at)? else {
        return Ok(None);
    };
    let (mut low, mut high) = (0, count);
    while high - low > 1 {
        let mid = low + (high - low) / 2;
        if at((anchor + mid) % count)?.is_some_and(|t| t >= anchor_at) {
            low = mid;
        } else {
            high = mid;
        }
    }
    Ok(Some(((anchor + low) % count) as u32 + 1))
}

/// Any volume that has something, and when: the first, then the middles
/// of ever smaller halves, so one empty run under half the volumes costs
/// at most two listings.
fn populated(
    count: usize,
    at: &mut impl FnMut(usize) -> Result<Option<i64>, String>,
) -> Result<Option<(usize, i64)>, String> {
    if count == 0 {
        return Ok(None);
    }
    if let Some(t) = at(0)? {
        return Ok(Some((0, t)));
    }
    let mut spans = std::collections::VecDeque::from([(0, count)]);
    while let Some((start, end)) = spans.pop_front() {
        if end - start < 2 {
            continue;
        }
        let mid = start + (end - start) / 2;
        if let Some(t) = at(mid)? {
            return Ok(Some((mid, t)));
        }
        spans.push_back((start, mid));
        spans.push_back((mid, end));
    }
    Ok(None)
}

/// Scans read newest first, made into a loop oldest first: at most `n`,
/// each older than the one after it and none an hour older than the
/// newest. The newest must be fresh, or the real-time feed has stopped
/// and the archive is the better source.
pub fn in_order(newest_first: Vec<Polar>, now: i64, n: usize) -> Result<Vec<Polar>, String> {
    let mut timed = newest_first.into_iter().filter_map(|p| Some((p.taken?, p)));
    let (newest_at, newest) = timed.next().ok_or("no live scan")?;
    if now - newest_at > STALE {
        return Err("the live radar has gone quiet".to_string());
    }
    let mut kept = vec![newest];
    let mut after = newest_at;
    for (at, scan) in timed {
        if kept.len() >= n.max(1) {
            break;
        }
        if at < after && newest_at - at <= LOOP_SPAN {
            kept.push(scan);
            after = at;
        }
    }
    kept.reverse();
    Ok(kept)
}

/// A newest scan older than this means the real-time feed has stopped.
const STALE: i64 = 30 * 60;

/// How far back a loop reaches at most.
const LOOP_SPAN: i64 = 60 * 60;

/// Chunks that hold a volume's lowest sweep: the start, then 120 radials
/// to a chunk, and a whole turn at half a degree is 720. One spare.
const FIRST_SWEEP: usize = 8;

/// The last `n` scans from `station`, oldest first, the newest taken
/// from the volume still being scanned when it has a whole sweep.
pub fn fetch_recent(station: &str, n: usize) -> Result<Vec<Polar>, String> {
    static HINTS: std::sync::Mutex<Vec<(String, u32)>> = std::sync::Mutex::new(Vec::new());
    let hint = HINTS
        .lock()
        .ok()
        .and_then(|h| h.iter().find(|(s, _)| s == station).map(|(_, v)| *v));
    let latest = latest_volume(hint, |volume| {
        let listing = crate::weather::get(&volume_url(station, volume, 1))?;
        Ok(chunks_in(&listing).first().map(|c| c.uploaded))
    })?
    .ok_or_else(|| format!("no live scans from {station}"))?;
    if let Ok(mut hints) = HINTS.lock() {
        hints.retain(|(s, _)| s != station);
        hints.push((station.to_string(), latest));
    }
    let mut newest_first = Vec::new();
    let mut volume = latest;
    // the newest volume may not have a whole sweep yet, and one may
    // have failed: a couple over
    for _ in 0..n.max(1) + 2 {
        if newest_first.len() >= n.max(1) {
            break;
        }
        if let Ok(scan) = read_volume(station, volume) {
            newest_first.push(scan);
        }
        volume = previous(volume);
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    in_order(newest_first, now, n)
}

/// The scan to show from one volume. A finished volume gives its first
/// sweep, which needs only its first few chunks, and is kept. One still
/// being scanned gives its latest whole sweep, and is read again next
/// time, when it has more.
fn read_volume(station: &str, volume: u32) -> Result<Polar, String> {
    static SHELF: std::sync::OnceLock<crate::radar::Shelf> = std::sync::OnceLock::new();
    let shelf = SHELF.get_or_init(Default::default);
    let mut chunks = chunks_in(&crate::weather::get(&volume_url(station, volume, 1000))?);
    // a chunk missing from the middle leaves a hole: keep what runs on
    // unbroken from the start
    let unbroken = chunks
        .iter()
        .enumerate()
        .take_while(|(i, c)| c.seq as usize == i + 1)
        .count();
    chunks.truncate(unbroken);
    let start = chunks
        .first()
        .ok_or("the volume has not started")?
        .key
        .clone();
    let read = |count: usize| -> Result<Polar, String> {
        let mut polar = crate::radar::decode(download(&chunks[..count.min(chunks.len())])?)?;
        if polar.station.is_empty() {
            polar.station = station.to_string();
        }
        Ok(polar)
    };
    if chunks.last().is_some_and(|c| c.last) {
        shelf.get_with(&start, |_| {
            read(FIRST_SWEEP).or_else(|_| read(chunks.len()))
        })
    } else {
        read(chunks.len())
    }
}

/// The chunks' bytes one after another, which is a volume file. Chunks
/// never change, so each is fetched once; a few at a time.
fn download(chunks: &[Chunk]) -> Result<Vec<u8>, String> {
    static KEPT: std::sync::Mutex<Vec<(String, std::sync::Arc<Vec<u8>>)>> =
        std::sync::Mutex::new(Vec::new());
    /// About two volumes' worth.
    const ROOM: usize = 160;
    let kept = |key: &str| {
        KEPT.lock()
            .ok()
            .and_then(|k| k.iter().find(|(k, _)| k == key).map(|(_, b)| b.clone()))
    };
    let mut parts: Vec<Option<std::sync::Arc<Vec<u8>>>> =
        chunks.iter().map(|c| kept(&c.key)).collect();
    let missing: Vec<usize> = (0..chunks.len()).filter(|&i| parts[i].is_none()).collect();
    let fetched: Vec<(usize, Result<Vec<u8>, String>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = missing
            .chunks(missing.len().div_ceil(8).max(1))
            .map(|mine| {
                scope.spawn(move || {
                    mine.iter()
                        .map(|&i| (i, crate::weather::get_bytes(&chunk_url(&chunks[i].key))))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_default())
            .collect()
    });
    for (i, bytes) in fetched {
        let bytes = std::sync::Arc::new(bytes?);
        if let Ok(mut k) = KEPT.lock() {
            k.push((chunks[i].key.clone(), bytes.clone()));
            let over = k.len().saturating_sub(ROOM);
            k.drain(..over);
        }
        parts[i] = Some(bytes);
    }
    let mut volume = Vec::new();
    for part in parts {
        volume.extend_from_slice(&part.ok_or("a chunk did not arrive")?);
    }
    Ok(volume)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(entries: &[(&str, &str)]) -> String {
        let body: String = entries
            .iter()
            .map(|(key, at)| {
                format!("<Contents><Key>{key}</Key><LastModified>{at}</LastModified><Size>9</Size></Contents>")
            })
            .collect();
        format!("<?xml version=\"1.0\"?><ListBucketResult>{body}</ListBucketResult>")
    }

    #[test]
    fn a_volume_is_listed_by_station_and_number() {
        assert_eq!(
            volume_url("KATX", 390, 1000),
            "https://unidata-nexrad-level2-chunks.s3.amazonaws.com/?list-type=2&prefix=KATX/390/&max-keys=1000"
        );
    }

    #[test]
    fn chunks_come_in_order_with_their_upload_times() {
        let xml = listing(&[
            ("KATX/390/20261210-153910-001-S", "2026-12-10T15:39:12.000Z"),
            ("KATX/390/20261210-153910-002-I", "2026-12-10T15:39:17.000Z"),
            ("KATX/390/20261210-153910-067-E", "2026-12-10T15:44:59.000Z"),
        ]);
        let chunks = chunks_in(&xml);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].key, "KATX/390/20261210-153910-001-S");
        assert_eq!(chunks[0].seq, 1);
        assert_eq!(chunks[0].uploaded, 1_796_917_152);
        assert!(!chunks[0].last);
        assert_eq!(chunks[1].seq, 2);
        assert_eq!(chunks[2].seq, 67);
        assert!(chunks[2].last);
    }

    #[test]
    fn chunks_left_from_an_older_scan_are_dropped() {
        let xml = listing(&[
            ("KATX/390/20261208-101500-003-I", "2026-12-08T10:15:30.000Z"),
            ("KATX/390/20261210-153910-001-S", "2026-12-10T15:39:12.000Z"),
            ("KATX/390/20261210-153910-002-I", "2026-12-10T15:39:17.000Z"),
        ]);
        let seqs: Vec<u32> = chunks_in(&xml).iter().map(|c| c.seq).collect();
        assert_eq!(seqs, vec![1, 2]);
    }

    #[test]
    fn names_that_are_not_chunks_are_skipped() {
        let xml = listing(&[
            ("KATX/390/index.html", "2026-12-10T15:39:12.000Z"),
            ("KATX/390/20261210-153910-001-S", "2026-12-10T15:39:12.000Z"),
        ]);
        assert_eq!(chunks_in(&xml).len(), 1);
    }

    #[test]
    fn volumes_go_round() {
        assert_eq!(next(5), 6);
        assert_eq!(next(VOLUMES), 1);
        assert_eq!(previous(5), 4);
        assert_eq!(previous(1), VOLUMES);
    }

    /// Upload times for every volume: `filled` in a row ending at
    /// `newest`, rising, and the rest empty.
    fn bucket(newest: u32, filled: u32) -> impl Fn(u32) -> Option<i64> {
        move |volume: u32| {
            let back = (newest + VOLUMES - volume) % VOLUMES;
            (back < filled).then(|| 1_000_000 - back as i64 * 300)
        }
    }

    #[test]
    fn the_newest_volume_is_found_wherever_it_is() {
        for newest in [1, 2, 390, 500, 998, 999] {
            for filled in [1, 3, 400, 998, 999] {
                let times = bucket(newest, filled);
                let mut asked = 0;
                let found = latest_volume(None, |v| {
                    asked += 1;
                    Ok(times(v))
                });
                assert_eq!(found, Ok(Some(newest)), "newest {newest}, filled {filled}");
                if filled >= 500 {
                    assert!(asked <= 12, "{asked} listings for newest {newest}");
                }
            }
        }
    }

    #[test]
    fn an_empty_bucket_has_no_newest_volume() {
        assert_eq!(latest_volume(None, |_| Ok(None)), Ok(None));
    }

    #[test]
    fn a_hint_walks_on_to_the_newest_in_a_few_listings() {
        let times = bucket(392, 998);
        let mut asked = 0;
        let found = latest_volume(Some(390), |v| {
            asked += 1;
            Ok(times(v))
        });
        assert_eq!(found, Ok(Some(392)));
        assert!(asked <= 4, "{asked} listings");
    }

    #[test]
    fn a_hint_that_went_empty_falls_back_to_a_search() {
        let times = bucket(700, 300);
        assert_eq!(latest_volume(Some(100), |v| Ok(times(v))), Ok(Some(700)));
    }

    #[test]
    fn a_failed_listing_is_an_error() {
        assert!(latest_volume(None, |_| Err("down".to_string())).is_err());
    }

    fn scan_at(taken: i64) -> Polar {
        let mut p = Polar::empty("KATX", 48.19, -122.49, 2.0, 0.25, 4);
        p.taken = Some(taken);
        p
    }

    fn times(scans: &[Polar]) -> Vec<i64> {
        scans.iter().map(|p| p.taken.unwrap()).collect()
    }

    #[test]
    fn scans_read_newest_first_loop_oldest_first() {
        let now = 10_000;
        let scans = vec![scan_at(9_950), scan_at(9_600), scan_at(9_250)];
        assert_eq!(
            times(&in_order(scans, now, 3).unwrap()),
            vec![9_250, 9_600, 9_950]
        );
    }

    #[test]
    fn a_loop_is_cut_to_its_length() {
        let scans = vec![scan_at(9_950), scan_at(9_600), scan_at(9_250)];
        assert_eq!(
            times(&in_order(scans, 10_000, 2).unwrap()),
            vec![9_600, 9_950]
        );
    }

    #[test]
    fn a_stale_feed_is_refused() {
        // the station's newest real-time scan is an hour old
        assert!(in_order(vec![scan_at(6_400)], 10_000, 1).is_err());
        assert!(in_order(Vec::new(), 10_000, 1).is_err());
    }

    #[test]
    fn scans_out_of_step_or_long_before_are_left_out() {
        // a volume that went round to one from two days ago, and one
        // newer than the scan after it
        let scans = vec![
            scan_at(9_950),
            scan_at(9_990),
            scan_at(9_600),
            scan_at(-160_000),
        ];
        assert_eq!(
            times(&in_order(scans, 10_000, 6).unwrap()),
            vec![9_600, 9_950]
        );
    }

    #[test]
    fn a_scan_with_no_time_is_left_out() {
        let mut untimed = scan_at(0);
        untimed.taken = None;
        let scans = vec![scan_at(9_950), untimed, scan_at(9_600)];
        assert_eq!(
            times(&in_order(scans, 10_000, 3).unwrap()),
            vec![9_600, 9_950]
        );
    }
}

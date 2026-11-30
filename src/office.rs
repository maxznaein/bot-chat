//! The words in Word (.docx) and PowerPoint (.pptx) files. Both are zip files
//! of XML: the text is pulled out here, on this PC, with nothing sent anywhere.

use std::io::Read;

/// The most text taken from one file.
const MAX_TEXT: usize = 40_000;
/// The biggest single part unpacked (a slide or the document body).
const MAX_PART: u64 = 20 * 1024 * 1024;

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?]) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes([*b.get(i)?, *b.get(i + 1)?, *b.get(i + 2)?, *b.get(i + 3)?]) as usize)
}

/// The files in a zip whose names pass `want`: (name, contents).
pub fn unzip(bytes: &[u8], want: impl Fn(&str) -> bool) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    // The "end of central directory" record is at the end, after an optional comment.
    let Some(end) = (0..bytes.len().saturating_sub(21)).rev().take(70_000).find(|&i| bytes[i..].starts_with(b"PK\x05\x06")) else { return out };
    let (Some(count), Some(mut at)) = (u16_at(bytes, end + 10), u32_at(bytes, end + 16)) else { return out };
    for _ in 0..count.min(5000) {
        if !bytes.get(at..).is_some_and(|b| b.starts_with(b"PK\x01\x02")) {
            break;
        }
        let (Some(method), Some(packed), Some(name_len), Some(extra), Some(comment), Some(local)) =
            (u16_at(bytes, at + 10), u32_at(bytes, at + 20), u16_at(bytes, at + 28), u16_at(bytes, at + 30), u16_at(bytes, at + 32), u32_at(bytes, at + 42))
        else {
            break;
        };
        let Some(name) = bytes.get(at + 46..at + 46 + name_len).map(|n| String::from_utf8_lossy(n).to_string()) else { break };
        at += 46 + name_len + extra + comment;
        if !want(&name) {
            continue;
        }
        // The file itself: a local header (with its own name and extra lengths), then the data.
        let (Some(ln), Some(le)) = (u16_at(bytes, local + 26), u16_at(bytes, local + 28)) else { continue };
        let start = local + 30 + ln + le;
        let Some(data) = bytes.get(start..start + packed) else { continue };
        let mut plain = Vec::new();
        let ok = match method {
            0 => {
                plain.extend_from_slice(data);
                true
            }
            8 => flate2::read::DeflateDecoder::new(data).take(MAX_PART).read_to_end(&mut plain).is_ok(),
            _ => false,
        };
        if ok {
            out.push((name, plain));
        }
    }
    out
}

/// The words in one XML part: the text inside `<{ns}:t>` tags, a new line for each paragraph (`</{ns}:p>`).
pub fn xml_text(xml: &str, ns: &str) -> String {
    let (open, open_attr, close, para, tab, br) = (format!("<{ns}:t>"), format!("<{ns}:t "), format!("</{ns}:t>"), format!("</{ns}:p>"), format!("<{ns}:tab/>"), format!("<{ns}:br/>"));
    let mut out = String::new();
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        if rest.starts_with(&open) || rest.starts_with(&open_attr) {
            let Some(gt) = rest.find('>') else { break };
            let body = &rest[gt + 1..];
            let end = body.find(&close).unwrap_or(body.len());
            out.push_str(&body[..end]);
            rest = &body[end..];
        } else {
            if rest.starts_with(&para) || rest.starts_with(&br) {
                out.push('\n');
            } else if rest.starts_with(&tab) {
                out.push(' ');
            }
            rest = &rest[1..];
        }
    }
    let out = out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'");
    out.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

fn number_in(name: &str) -> u32 {
    name.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)
}

fn capped(text: String) -> String {
    if text.chars().count() > MAX_TEXT {
        text.chars().take(MAX_TEXT).collect::<String>() + "\n… (the rest is left out: the file is very long)"
    } else {
        text
    }
}

/// The words in a Word document (.docx).
pub fn docx_text(bytes: &[u8]) -> Result<String, String> {
    let parts = unzip(bytes, |n| n == "word/document.xml");
    let (_, xml) = parts.first().ok_or("That Word file couldn't be opened (it may be the old .doc kind, or damaged).")?;
    let text = xml_text(&String::from_utf8_lossy(xml), "w");
    if text.is_empty() {
        return Err("That Word file has no words in it (it may be only pictures).".into());
    }
    Ok(capped(text))
}

/// The words in a PowerPoint (.pptx), slide by slide, with the speaker's notes.
pub fn pptx_text(bytes: &[u8]) -> Result<String, String> {
    let is_slide = |n: &str| n.starts_with("ppt/slides/slide") && n.ends_with(".xml");
    let is_note = |n: &str| n.starts_with("ppt/notesSlides/notesSlide") && n.ends_with(".xml");
    let parts = unzip(bytes, |n| is_slide(n) || is_note(n));
    let mut slides: Vec<(u32, String)> = parts.iter().filter(|(n, _)| is_slide(n)).map(|(n, x)| (number_in(n), xml_text(&String::from_utf8_lossy(x), "a"))).collect();
    if slides.is_empty() {
        return Err("That PowerPoint couldn't be opened (it may be the old .ppt kind, or damaged).".into());
    }
    slides.sort_by_key(|(n, _)| *n);
    let mut out = Vec::new();
    for (n, text) in &slides {
        let notes = parts.iter().find(|(name, _)| is_note(name) && number_in(name) == *n).map(|(_, x)| xml_text(&String::from_utf8_lossy(x), "a")).unwrap_or_default();
        // A slide's notes page repeats its number on its own line.
        let notes: String = notes.lines().filter(|l| l.trim() != n.to_string()).collect::<Vec<_>>().join("\n");
        let body = if text.is_empty() { "(no words: a picture or diagram)" } else { text };
        out.push(if notes.is_empty() { format!("Slide {n}:\n{body}") } else { format!("Slide {n}:\n{body}\nNotes: {notes}") });
    }
    Ok(capped(out.join("\n\n")))
}

// ---------- making a slide deck (.pptx) ----------

/// A zip file of these (name, contents) pairs, stored as they are, with proper checksums.
pub fn zip_stored(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut dir) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let at = out.len() as u32;
        let mut head = Vec::new();
        head.extend_from_slice(&[20, 0, 0, 0, 0, 0]); // version needed, flags, stored
        head.extend_from_slice(&[0, 0, 0x21, 0]); // time 00:00, date 1 Jan 1980
        head.extend_from_slice(&crc.sum().to_le_bytes());
        head.extend_from_slice(&(data.len() as u32).to_le_bytes());
        head.extend_from_slice(&(data.len() as u32).to_le_bytes());
        head.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&head);
        out.extend_from_slice(&[0, 0]); // extra length
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        dir.extend_from_slice(b"PK\x01\x02");
        dir.extend_from_slice(&[20, 0]); // made by
        dir.extend_from_slice(&head);
        dir.extend_from_slice(&[0; 12]); // extra, comment, disk, attributes
        dir.extend_from_slice(&at.to_le_bytes());
        dir.extend_from_slice(name.as_bytes());
    }
    let dir_at = out.len() as u32;
    out.extend_from_slice(&dir);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(dir.len() as u32).to_le_bytes());
    out.extend_from_slice(&dir_at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

/// One slide: its title and its points.
#[derive(Debug, PartialEq, Clone)]
pub struct Slide {
    pub title: String,
    pub points: Vec<String>,
}

/// The slides in a Bot's text: each starts with a heading line ("# Title"),
/// followed by its points ("- point"). Other lines become points too.
pub fn slides_from(text: &str) -> Vec<Slide> {
    let mut slides: Vec<Slide> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("```") || t == "---" {
            continue;
        }
        let clean = |s: &str| s.replace("**", "").replace('`', "").split_whitespace().collect::<Vec<_>>().join(" ");
        if t.starts_with('#') {
            slides.push(Slide { title: clean(t.trim_start_matches('#')).chars().take(90).collect(), points: Vec::new() });
        } else if let Some(s) = slides.last_mut() {
            let point = clean(t.trim_start_matches(['-', '*', '\u{2022}']).trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ')'));
            if !point.is_empty() && s.points.len() < 8 {
                s.points.push(point.chars().take(220).collect());
            }
        }
    }
    slides.truncate(40);
    slides
}

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const TREE_START: &str = "<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";

/// A filled rectangle (sizes in EMU: 914400 to the inch; the slide is 12192000 by 6858000).
fn rect(id: u32, x: i64, y: i64, w: i64, h: i64, colour: &str) -> String {
    format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Shape {id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val=\"{colour}\"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-GB\"/></a:p></p:txBody></p:sp>")
}

/// A box of text: each paragraph is (its words, whether it's a bullet point).
#[allow(clippy::too_many_arguments)]
fn text_box(id: u32, x: i64, y: i64, w: i64, h: i64, paras: &[(String, bool)], size: u32, bold: bool, colour: &str, anchor: &str) -> String {
    let mut body = String::new();
    for (words, bullet) in paras {
        let ppr = if *bullet { "<a:pPr marL=\"342900\" indent=\"-342900\"><a:spcBef><a:spcPts val=\"900\"/></a:spcBef><a:buFont typeface=\"Arial\"/><a:buChar char=\"\u{2022}\"/></a:pPr>" } else { "<a:pPr><a:buNone/></a:pPr>" };
        body += &format!("<a:p>{ppr}<a:r><a:rPr lang=\"en-GB\" sz=\"{}\" b=\"{}\" dirty=\"0\"><a:solidFill><a:srgbClr val=\"{colour}\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>", size * 100, u8::from(bold), xml_esc(words));
    }
    if body.is_empty() {
        body = "<a:p><a:endParaRPr lang=\"en-GB\"/></a:p>".into();
    }
    format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Text {id}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap=\"square\" lIns=\"91440\" tIns=\"45720\" rIns=\"91440\" bIns=\"45720\" anchor=\"{anchor}\"><a:normAutofit/></a:bodyPr><a:lstStyle/>{body}</p:txBody></p:sp>")
}

fn slide_xml(n: usize, s: &Slide, accent: &str) -> String {
    let shapes = if n == 0 {
        // The opening slide: a coloured band, the title big, a line under it.
        let sub: Vec<(String, bool)> = s.points.iter().take(2).map(|p| (p.clone(), false)).collect();
        format!("{}{}{}", rect(2, 0, 0, 12192000, 6858000, accent), text_box(3, 914400, 1905000, 10363200, 1828800, &[(s.title.clone(), false)], 48, true, "FFFFFF", "b"), text_box(4, 914400, 3886200, 10363200, 1371600, &sub, 22, false, "FFFFFF", "t"))
    } else {
        let size = if s.points.len() > 5 || s.points.iter().any(|p| p.len() > 110) { 20 } else { 24 };
        let points: Vec<(String, bool)> = s.points.iter().map(|p| (p.clone(), true)).collect();
        format!("{}{}{}", rect(2, 0, 0, 228600, 6858000, accent), text_box(3, 685800, 381000, 10896600, 1143000, &[(s.title.clone(), false)], 34, true, "1F2329", "ctr"), text_box(4, 685800, 1676400, 10896600, 4648200, &points, size, false, "33383F", "t"))
    };
    format!("{XML}<p:sld {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>{TREE_START}{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>")
}

const THEME: &str = "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Bot Chat\"><a:themeElements><a:clrScheme name=\"Bot Chat\"><a:dk1><a:srgbClr val=\"000000\"/></a:dk1><a:lt1><a:srgbClr val=\"FFFFFF\"/></a:lt1><a:dk2><a:srgbClr val=\"1F2329\"/></a:dk2><a:lt2><a:srgbClr val=\"F6F8FB\"/></a:lt2><a:accent1><a:srgbClr val=\"2F86D6\"/></a:accent1><a:accent2><a:srgbClr val=\"F5A742\"/></a:accent2><a:accent3><a:srgbClr val=\"35B6C4\"/></a:accent3><a:accent4><a:srgbClr val=\"E72E3B\"/></a:accent4><a:accent5><a:srgbClr val=\"7F6BE0\"/></a:accent5><a:accent6><a:srgbClr val=\"3DAA6D\"/></a:accent6><a:hlink><a:srgbClr val=\"2F86D6\"/></a:hlink><a:folHlink><a:srgbClr val=\"7F6BE0\"/></a:folHlink></a:clrScheme><a:fontScheme name=\"Bot Chat\"><a:majorFont><a:latin typeface=\"Arial\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:majorFont><a:minorFont><a:latin typeface=\"Arial\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:minorFont></a:fontScheme><a:fmtScheme name=\"Bot Chat\"><a:fillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w=\"9525\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln><a:ln w=\"19050\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln><a:ln w=\"28575\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>";

/// A slide deck (.pptx) from slides: the first is the opening slide (its
/// points are the subtitle), the rest have a title and bullet points.
pub fn pptx(slides: &[Slide], accent: &str) -> Vec<u8> {
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let ct = "application/vnd.openxmlformats-officedocument";
    let mut types = format!("{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/ppt/presentation.xml\" ContentType=\"{ct}.presentationml.presentation.main+xml\"/><Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"{ct}.presentationml.slideMaster+xml\"/><Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"{ct}.presentationml.slideLayout+xml\"/><Override PartName=\"/ppt/theme/theme1.xml\" ContentType=\"{ct}.theme+xml\"/>");
    let mut pres_rels = format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{rel}/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/><Relationship Id=\"rId2\" Type=\"{rel}/theme\" Target=\"theme/theme1.xml\"/>");
    let mut ids = String::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (n, s) in slides.iter().enumerate() {
        let k = n + 1;
        types += &format!("<Override PartName=\"/ppt/slides/slide{k}.xml\" ContentType=\"{ct}.presentationml.slide+xml\"/>");
        pres_rels += &format!("<Relationship Id=\"rId{}\" Type=\"{rel}/slide\" Target=\"slides/slide{k}.xml\"/>", k + 2);
        ids += &format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 255 + k, k + 2);
        files.push((format!("ppt/slides/slide{k}.xml"), slide_xml(n, s, accent).into_bytes()));
        files.push((format!("ppt/slides/_rels/slide{k}.xml.rels"), format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{rel}/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/></Relationships>").into_bytes()));
    }
    types += "</Types>";
    pres_rels += "</Relationships>";
    let text_styles = "<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz=\"3400\"/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr sz=\"2400\"/></a:lvl1pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz=\"1800\"/></a:lvl1pPr></p:otherStyle></p:txStyles>";
    let mut all: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), types.into_bytes()),
        ("_rels/.rels".into(), format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{rel}/officeDocument\" Target=\"ppt/presentation.xml\"/></Relationships>").into_bytes()),
        ("ppt/presentation.xml".into(), format!("{XML}<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"12192000\" cy=\"6858000\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>").into_bytes()),
        ("ppt/_rels/presentation.xml.rels".into(), pres_rels.into_bytes()),
        ("ppt/slideMasters/slideMaster1.xml".into(), format!("{XML}<p:sldMaster {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>{TREE_START}</p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst>{text_styles}</p:sldMaster>").into_bytes()),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{rel}/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/><Relationship Id=\"rId2\" Type=\"{rel}/theme\" Target=\"../theme/theme1.xml\"/></Relationships>").into_bytes()),
        ("ppt/slideLayouts/slideLayout1.xml".into(), format!("{XML}<p:sldLayout {NS} type=\"blank\" preserve=\"1\"><p:cSld name=\"Blank\">{TREE_START}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>").into_bytes()),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(), format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{rel}/slideMaster\" Target=\"../slideMasters/slideMaster1.xml\"/></Relationships>").into_bytes()),
        ("ppt/theme/theme1.xml".into(), format!("{XML}{THEME}").into_bytes()),
    ];
    all.extend(files);
    zip_stored(&all)
}

/// True for an old-style Office file (.doc, .ppt, .xls): they all start the same way.
pub fn is_old_office(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
}

/// A piece of text worth keeping: mostly letters and spaces, with real words in it.
fn wordy(run: &str) -> bool {
    let t = run.trim();
    let n = t.chars().count();
    if n < 4 {
        return false;
    }
    let good = t.chars().filter(|c| c.is_alphabetic() || *c == ' ').count();
    let letters = t.chars().filter(|c| c.is_alphabetic()).count();
    good * 10 >= n * 7 && letters * 2 >= n && (n >= 12 || t.contains(' ')) && !t.contains("\\") && !t.starts_with("Times New") && !t.starts_with("Arial")
}

/// The words in an old-style Word or PowerPoint file (.doc, .ppt). These
/// aren't zip files: the text sits inside in plain runs (one byte or two
/// bytes a letter), which are picked out here. Layout is lost and a little
/// may be missed, but the words are there.
pub fn old_office_text(bytes: &[u8]) -> Result<String, String> {
    if !is_old_office(bytes) {
        return Err("That isn't an old-style Word or PowerPoint file.".into());
    }
    // A letter, digit or everyday punctuation mark (Windows-1252), or a paragraph/cell end.
    let one = |b: u8| -> Option<char> {
        match b {
            0x20..=0x7E => Some(b as char),
            0x0D | 0x0B | 0x0C => Some('\n'),
            0x09 | 0x07 => Some('\t'),
            0x85 => Some('…'),
            0x91 | 0x92 => Some('\''),
            0x93 | 0x94 => Some('"'),
            0x96 | 0x97 => Some('-'),
            0xA3 => Some('£'),
            0xB0 => Some('°'),
            0xB2 => Some('²'),
            0xB3 => Some('³'),
            0xBD => Some('½'),
            _ => None,
        }
    };
    let two = |lo: u8, hi: u8| -> Option<char> {
        match hi {
            0 => one(lo).filter(|_| lo < 0x80).or(match lo {
                0xA3 => Some('£'),
                0xB0 => Some('°'),
                0xB2 => Some('²'),
                0xB3 => Some('³'),
                0xBD => Some('½'),
                _ => None,
            }),
            // Curly quotes, dashes, the ellipsis and arrows.
            0x20 => match lo {
                0x18 | 0x19 => Some('\''),
                0x1C | 0x1D => Some('"'),
                0x13 | 0x14 => Some('-'),
                0x26 => Some('…'),
                0x22 => Some('•'),
                _ => None,
            },
            0x21 if lo == 0x92 => Some('→'),
            0x21 if lo == 0xCC => Some('⇌'),
            _ => None,
        }
    };
    let mut runs: Vec<String> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        // Two bytes a letter first (a run of these never looks like one-byte text).
        let mut run = String::new();
        let mut j = i;
        while j + 1 < bytes.len() {
            match two(bytes[j], bytes[j + 1]) {
                Some(c) => run.push(c),
                None => break,
            }
            j += 2;
        }
        if run.chars().count() < 6 {
            run.clear();
            j = i;
            while j < bytes.len() {
                match one(bytes[j]) {
                    Some(c) => run.push(c),
                    None => break,
                }
                j += 1;
            }
            if run.chars().count() < 16 {
                i += 1;
                continue;
            }
        }
        runs.push(run);
        i = j.max(i + 1);
    }
    let mut lines: Vec<String> = Vec::new();
    for run in runs {
        for line in run.split('\n') {
            let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            if wordy(&line) && lines.last() != Some(&line) {
                lines.push(line);
            }
        }
    }
    if lines.is_empty() {
        return Err("I couldn't find any words in that old-style file (it may be only pictures).".into());
    }
    Ok(capped(lines.join("\n")))
}

/// Which kind of Office file these bytes are, if either: "docx" or "pptx".
pub fn kind_of(bytes: &[u8]) -> Option<&'static str> {
    if is_old_office(bytes) {
        return Some("old");
    }
    if !bytes.starts_with(b"PK") {
        return None;
    }
    let found = unzip(bytes, |n| n == "word/document.xml" || n == "ppt/presentation.xml");
    match found.first().map(|(n, _)| n.as_str()) {
        Some("word/document.xml") => Some("docx"),
        Some("ppt/presentation.xml") => Some("pptx"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A small zip, made the way Office makes them (deflated), or stored.
    fn zip(files: &[(&str, &str)], deflate: bool) -> Vec<u8> {
        let (mut out, mut dir) = (Vec::new(), Vec::new());
        for (name, text) in files {
            let data = if deflate {
                let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(text.as_bytes()).unwrap();
                e.finish().unwrap()
            } else {
                text.as_bytes().to_vec()
            };
            let at = out.len() as u32;
            let method: u16 = if deflate { 8 } else { 0 };
            let mut head = Vec::new();
            head.extend_from_slice(&[0x14, 0, 0, 0]);
            head.extend_from_slice(&method.to_le_bytes());
            head.extend_from_slice(&[0; 8]); // time, date, crc
            head.extend_from_slice(&(data.len() as u32).to_le_bytes());
            head.extend_from_slice(&(text.len() as u32).to_le_bytes());
            head.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&head);
            out.extend_from_slice(&[0, 0]); // extra length
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&data);
            dir.extend_from_slice(b"PK\x01\x02");
            dir.extend_from_slice(&[0x14, 0]); // made by
            dir.extend_from_slice(&head);
            dir.extend_from_slice(&[0; 12]); // extra, comment, disk, attrs
            dir.extend_from_slice(&at.to_le_bytes());
            dir.extend_from_slice(name.as_bytes());
        }
        let dir_at = out.len() as u32;
        out.extend_from_slice(&dir);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(dir.len() as u32).to_le_bytes());
        out.extend_from_slice(&dir_at.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    #[test]
    fn a_word_file_gives_its_paragraphs() {
        let xml = r#"<w:document><w:body><w:p><w:r><w:t>Atoms &amp; ions</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">An atom has </w:t></w:r><w:r><w:t>no charge.</w:t></w:r></w:p><w:tbl><w:p><w:r><w:t>Proton</w:t><w:tab/><w:t>+1</w:t></w:r></w:p></w:tbl></w:body></w:document>"#;
        for deflate in [true, false] {
            let z = zip(&[("[Content_Types].xml", "<Types/>"), ("word/document.xml", xml)], deflate);
            assert_eq!(docx_text(&z).unwrap(), "Atoms & ions\nAn atom has no charge.\nProton +1");
            assert_eq!(kind_of(&z), Some("docx"));
        }
    }

    #[test]
    fn a_powerpoint_gives_its_slides_in_order_with_notes() {
        let slide = |t: &str| format!("<p:sld><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>");
        let z = zip(
            &[
                ("ppt/presentation.xml", "<p/>"),
                ("ppt/slides/slide10.xml", &slide("Ten")),
                ("ppt/slides/slide2.xml", "<p:sld><p:pic/></p:sld>"),
                ("ppt/slides/slide1.xml", &slide("Rates of reaction")),
                ("ppt/notesSlides/notesSlide1.xml", "<p:notes><a:p><a:r><a:t>Ask about catalysts</a:t></a:r></a:p><a:p><a:r><a:t>1</a:t></a:r></a:p></p:notes>"),
                ("ppt/slides/_rels/slide1.xml.rels", "<x/>"),
            ],
            true,
        );
        assert_eq!(pptx_text(&z).unwrap(), "Slide 1:\nRates of reaction\nNotes: Ask about catalysts\n\nSlide 2:\n(no words: a picture or diagram)\n\nSlide 10:\nTen");
        assert_eq!(kind_of(&z), Some("pptx"));
    }

    #[test]
    fn an_old_word_file_gives_its_words() {
        let mut f = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        f.extend_from_slice(&[0, 1, 2, 3, 0xFF, 0xFE, 0x10]);
        // One byte a letter, with a paragraph end and a curly apostrophe.
        f.extend_from_slice(b"Q1. Describe the structure of an atom.\rThe atom\x92s nucleus contains protons.\r");
        f.extend_from_slice(&[0x01, 0x00, 0xFF, 0x13]);
        // Two bytes a letter.
        for c in "Carbon has four outer electrons.".encode_utf16() {
            f.extend_from_slice(&c.to_le_bytes());
        }
        f.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x03]);
        f.extend_from_slice(b"Times New Roman\x00\x00Arial\x00xK\\j#@!~~~~~~~~~~~~~~~~~");
        let t = old_office_text(&f).unwrap();
        assert_eq!(t, "Q1. Describe the structure of an atom.\nThe atom's nucleus contains protons.\nCarbon has four outer electrons.");
        assert_eq!(kind_of(&f), Some("old"));
        assert!(old_office_text(b"hello").is_err());
    }

    /// Reads a real old-style file: BOTCHAT_OLD_FILE=path cargo test -- --ignored old_file --nocapture
    #[test]
    #[ignore]
    fn a_real_old_file_can_be_read() {
        let Ok(path) = std::env::var("BOTCHAT_OLD_FILE") else { return };
        let t = old_office_text(&std::fs::read(path).unwrap()).unwrap();
        println!("{} lines, {} characters\n{}", t.lines().count(), t.chars().count(), t.chars().take(2500).collect::<String>());
    }

    #[test]
    fn a_slide_deck_is_built_from_headings_and_points() {
        let text = "# Why volcanoes erupt\n- Magma rises through the crust\n- **Pressure** builds up\n\n# Types of volcano\n1. Shield\n2. Composite\nA line that is just words\n```\n# Summary";
        let slides = slides_from(text);
        assert_eq!(slides.len(), 3);
        assert_eq!(slides[0], Slide { title: "Why volcanoes erupt".into(), points: vec!["Magma rises through the crust".into(), "Pressure builds up".into()] });
        assert_eq!(slides[1].points, vec!["Shield".to_string(), "Composite".to_string(), "A line that is just words".to_string()]);
        assert!(slides[2].points.is_empty());
        assert!(slides_from("no headings here\n- a point").is_empty());
        // The file reads back as a PowerPoint with the same words, in order.
        let deck = pptx(&slides, "2F86D6");
        assert_eq!(kind_of(&deck), Some("pptx"));
        let read = pptx_text(&deck).unwrap();
        assert!(read.starts_with("Slide 1:\nWhy volcanoes erupt\nMagma rises through the crust\nPressure builds up\n\nSlide 2:\nTypes of volcano\nShield"), "{read}");
        // Its parts are all there, each with a proper checksum, and awkward characters are safe.
        let parts = unzip(&deck, |_| true);
        for name in ["[Content_Types].xml", "_rels/.rels", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels", "ppt/slideMasters/slideMaster1.xml", "ppt/slideLayouts/slideLayout1.xml", "ppt/theme/theme1.xml", "ppt/slides/slide3.xml", "ppt/slides/_rels/slide3.xml.rels"] {
            assert!(parts.iter().any(|(n, _)| n == name), "{name}");
        }
        let odd = pptx(&[Slide { title: "Fish & <chips> \"today\"".into(), points: vec![] }], "2F86D6");
        let xml = String::from_utf8(unzip(&odd, |n| n == "ppt/slides/slide1.xml")[0].1.clone()).unwrap();
        assert!(xml.contains("Fish &amp; &lt;chips&gt; &quot;today&quot;"));
        let z = zip_stored(&[("a.txt".into(), b"hello".to_vec())]);
        assert_eq!(&z[14..18], &0x3610a686u32.to_le_bytes(), "the CRC-32 of hello");
    }

    #[test]
    fn other_files_are_not_office_files() {
        assert_eq!(kind_of(b"%PDF-1.4"), None);
        assert_eq!(kind_of(&zip(&[("readme.txt", "hi")], true)), None);
        assert!(docx_text(b"not a zip at all").is_err());
        assert!(pptx_text(&[]).is_err());
        assert!(unzip(b"PK\x05\x06", |_| true).is_empty());
    }
}

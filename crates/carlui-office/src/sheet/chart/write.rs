//! Bu modül "grafiği Excel'in anlayacağı XML'e çevirelim" sorununu çözüyor.

use super::*;

pub(super) const C_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
pub(super) const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

// ---------------------------------------------------------------- xlsx yazma

pub(super) fn chart_xml(book: &Book, here: usize, ch: &Chart) -> String {
    let d = data(book, here, ch);
    let sheet = &book.sheets[here].name;
    let mut x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<c:chartSpace xmlns:c=\"{C_NS}\" xmlns:a=\"{A_NS}\" xmlns:r=\"{R_NS}\"><c:roundedCorners val=\"0\"/><c:chart>");
    match &ch.title {
        Some(t) if !t.is_empty() => {
            x.push_str(&format!("<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/>", escape(t)));
        }
        Some(_) => x.push_str("<c:autoTitleDeleted val=\"1\"/>"),
        None => x.push_str("<c:autoTitleDeleted val=\"0\"/>"),
    }
    x.push_str("<c:plotArea><c:layout/>");
    let open = match ch.kind {
        Kind::Column => "<c:barChart><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>",
        Kind::Bar => "<c:barChart><c:barDir val=\"bar\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>",
        Kind::Line => "<c:lineChart><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>",
        Kind::Pie => "<c:pieChart><c:varyColors val=\"1\"/>",
    };
    x.push_str(open);
    for (i, s) in ch.series.iter().enumerate() {
        x.push_str(&format!("<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/>"));
        let (name, vals, color) = &d.series[i];
        match &s.name {
            Some(r) => x.push_str(&format!("<c:tx><c:strRef><c:f>{}</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>{}</c:v></c:pt></c:strCache></c:strRef></c:tx>", escape(&r.to_ref(sheet)), escape(name))),
            None if !s.label.is_empty() => x.push_str(&format!("<c:tx><c:v>{}</c:v></c:tx>", escape(&s.label))),
            None => {}
        }
        let fill = format!("<a:solidFill><a:srgbClr val=\"{color:06X}\"/></a:solidFill>");
        match ch.kind {
            Kind::Column | Kind::Bar => x.push_str(&format!("<c:spPr>{fill}</c:spPr><c:invertIfNegative val=\"0\"/>")),
            Kind::Line => x.push_str(&format!("<c:spPr><a:ln w=\"28575\" cap=\"rnd\">{fill}<a:round/></a:ln></c:spPr><c:marker><c:symbol val=\"circle\"/><c:size val=\"5\"/><c:spPr>{fill}</c:spPr></c:marker>")),
            Kind::Pie => {
                for k in 0..vals.len() {
                    x.push_str(&format!("<c:dPt><c:idx val=\"{k}\"/><c:bubble3D val=\"0\"/><c:spPr><a:solidFill><a:srgbClr val=\"{:06X}\"/></a:solidFill><a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill></a:ln></c:spPr></c:dPt>", PALETTE[k % PALETTE.len()]));
                }
            }
        }
        if let Some(r) = &s.cat {
            x.push_str(&format!("<c:cat><c:strRef><c:f>{}</c:f><c:strCache><c:ptCount val=\"{}\"/>", escape(&r.to_ref(sheet)), d.cats.len()));
            for (k, c) in d.cats.iter().enumerate() {
                x.push_str(&format!("<c:pt idx=\"{k}\"><c:v>{}</c:v></c:pt>", escape(c)));
            }
            x.push_str("</c:strCache></c:strRef></c:cat>");
        }
        x.push_str(&format!("<c:val><c:numRef><c:f>{}</c:f><c:numCache><c:formatCode>{}</c:formatCode><c:ptCount val=\"{}\"/>", escape(&s.val.to_ref(sheet)), escape(&d.fmt), vals.len()));
        for (k, v) in vals.iter().enumerate() {
            if let Some(v) = v {
                x.push_str(&format!("<c:pt idx=\"{k}\"><c:v>{v}</c:v></c:pt>"));
            }
        }
        x.push_str("</c:numCache></c:numRef></c:val>");
        if ch.kind == Kind::Line {
            x.push_str("<c:smooth val=\"0\"/>");
        }
        x.push_str("</c:ser>");
    }
    let axes = |cat_pos: &str, val_pos: &str| {
        format!(
            "<c:catAx><c:axId val=\"500000001\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{cat_pos}\"/><c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"500000002\"/><c:crosses val=\"autoZero\"/><c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/></c:catAx><c:valAx><c:axId val=\"500000002\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{val_pos}\"/><c:majorGridlines><c:spPr><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"D9D9D9\"/></a:solidFill></a:ln></c:spPr></c:majorGridlines><c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"500000001\"/><c:crosses val=\"autoZero\"/><c:crossBetween val=\"between\"/></c:valAx>"
        )
    };
    let ids = "<c:axId val=\"500000001\"/><c:axId val=\"500000002\"/>";
    match ch.kind {
        Kind::Column => x.push_str(&format!("<c:gapWidth val=\"150\"/>{ids}</c:barChart>{}", axes("b", "l"))),
        Kind::Bar => x.push_str(&format!("<c:gapWidth val=\"150\"/>{ids}</c:barChart>{}", axes("l", "b"))),
        Kind::Line => x.push_str(&format!("<c:marker val=\"1\"/>{ids}</c:lineChart>{}", axes("b", "l"))),
        Kind::Pie => x.push_str("<c:firstSliceAng val=\"0\"/></c:pieChart>"),
    }
    x.push_str("</c:plotArea><c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend><c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart></c:chartSpace>");
    x
}

pub(super) fn anchor_xml(tag: &str, a: &Anchor) -> String {
    let p = tag.rsplit_once(':').map(|(p, _)| format!("{p}:")).unwrap_or_default();
    format!("<{tag}><{p}col>{}</{p}col><{p}colOff>{}</{p}colOff><{p}row>{}</{p}row><{p}rowOff>{}</{p}rowOff></{tag}>", a.c, a.dx, a.r, a.dy)
}

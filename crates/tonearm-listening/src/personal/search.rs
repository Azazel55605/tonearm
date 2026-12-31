use super::{Catalog, Db, Error, Scope, Value, invalid, json};
use sqlx::{QueryBuilder, Sqlite};

fn tokens(input: &str) -> Result<Vec<String>, Error> {
    if input.chars().count() > 500 {
        return Err(invalid("Use a shorter search."));
    }
    let mut list = Vec::new();
    let mut word = String::new();
    let mut quote = false;
    for ch in input.chars() {
        if ch == '"' {
            quote = !quote;
        } else if !quote && ch.is_whitespace() {
            if !word.is_empty() {
                list.push(std::mem::take(&mut word));
            }
        } else {
            word.push(ch);
        }
    }
    if quote {
        return Err(invalid("Close the quotation marks."));
    }
    if !word.is_empty() {
        list.push(word);
    }
    if list.is_empty() || list.len() > 20 {
        return Err(invalid("Enter between 1 and 20 search terms."));
    }
    Ok(list)
}

fn year(s: &str) -> Result<i64, Error> {
    s.parse()
        .ok()
        .filter(|y| (1000..=2999).contains(y))
        .ok_or_else(|| invalid("Enter a year or a year range."))
}

fn contains(q: &mut QueryBuilder<Sqlite>, column: &str, text: &str) {
    q.push("instr(lower(")
        .push(column)
        .push("),lower(")
        .push_bind(text.to_owned())
        .push("))>0");
}

fn filter(q: &mut QueryBuilder<Sqlite>, user: i64, token: &str) -> Result<Option<String>, Error> {
    let (field, value) = token.split_once(':').unwrap_or(("", token));
    if value.trim().is_empty() {
        return Err(invalid("Enter a value for each filter."));
    }
    q.push(" AND ");
    let field = field.to_ascii_lowercase();
    let col = match field.as_str() {
        "year" => {
            let (a, b) = value.split_once('-').unwrap_or((value, value));
            let (a, b) = (year(a)?, year(b)?);
            q.push("t.year BETWEEN ")
                .push_bind(a.min(b))
                .push(" AND ")
                .push_bind(a.max(b));
            return Ok(None);
        }
        "tag" | "tagid" => {
            q.push("t.id IN (SELECT m.track_id FROM personal_tag_tracks m JOIN personal_tags g ON g.id=m.tag_id WHERE g.user_id=")
                .push_bind(user).push(if field=="tag"{" AND g.name="}else{" AND g.id="}).push_bind(value.to_owned()).push(")");
            return Ok(None);
        }
        "artist" => "t.artist",
        "albumartist" => "t.album_artist",
        "title" => "t.title",
        "album" => "t.album",
        "genre" => "t.genre",
        "composer" => "t.composer",
        "codec" => "t.codec",
        "path" => "f.rel",
        "lyrics" => "f.lyrics",
        "" => {
            q.push("(");
            contains(q, "t.title||' '||t.artist||' '||t.album", value);
            q.push(" OR ");
            contains(q, "f.lyrics", value);
            q.push(")");
            return Ok(Some(value.to_lowercase()));
        }
        _ => return Err(invalid("Unknown search filter.")),
    };
    contains(q, col, value);
    Ok((field == "lyrics").then(|| value.to_lowercase()))
}

fn hit(text: &str, terms: &[String]) -> Value {
    if terms.is_empty() {
        return Value::Null;
    }
    for (index, (ms, line)) in tonearm_library::lyrics::parse(text.trim_start_matches('\u{feff}'))
        .into_iter()
        .enumerate()
    {
        let lower = line.to_lowercase();
        if terms.iter().any(|term| lower.contains(term)) {
            return json!({"line":line,"index":index,"positionMs":ms});
        }
    }
    Value::Null
}

pub(super) async fn find<C: Catalog>(
    db: &mut Db,
    scope: Scope,
    catalog: &C,
    query: &str,
    offset: u32,
    limit: u32,
) -> Result<Value, Error> {
    let limit = limit.clamp(1, 100);
    let mut q = QueryBuilder::new(
        "SELECT t.id,f.lyrics FROM listening_tracks t JOIN personal_files f ON t.id=f.id WHERE 1",
    );
    let mut terms = Vec::new();
    for token in tokens(query)? {
        if let Some(term) = filter(&mut q, scope.owner(), &token)? {
            terms.push(term);
        }
    }
    q.push(" ORDER BY t.title COLLATE NOCASE,t.id LIMIT ")
        .push_bind(limit + 1)
        .push(" OFFSET ")
        .push_bind(offset);
    let mut rows: Vec<(i64, Option<String>)> = q.build_query_as().fetch_all(&mut *db).await?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let ids: Vec<_> = rows.iter().map(|r| r.0).collect();
    let mut tracks = catalog.tracks(db, &ids).await?;
    let items: Vec<_> = rows
        .into_iter()
        .filter_map(|(id, text)| {
            let track = tracks.remove(&id)?;
            Some(json!({"track":track,"lyric":hit(text.as_deref().unwrap_or_default(),&terms)}))
        })
        .collect();
    Ok(json!({"items":items,"next":more.then(||offset.saturating_add(limit))}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_tokens_and_lrc() {
        assert_eq!(
            tokens(r#"genre:jazz artist:"Some Person" year:1970-1980"#).unwrap(),
            ["genre:jazz", "artist:Some Person", "year:1970-1980"]
        );
        assert!(tokens("title:\"").is_err());
        assert_eq!(
            hit("[00:00]a\n[00:04.25]Example", &["ample".into()])["positionMs"],
            4250
        );
        assert!(hit("example", &["ample".into()])["positionMs"].is_null());
    }
}

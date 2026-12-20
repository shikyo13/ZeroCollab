//! Project material is stored once per digest. Snapshots carry metadata only.
//! Loading a local file, posting it, and sending an excerpt are separate acts.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use std::io::{Cursor, Read};

pub(super) const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS assets(hash TEXT PRIMARY KEY,kind TEXT NOT NULL,bytes BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS material(post INTEGER PRIMARY KEY REFERENCES posts(id),hash TEXT NOT NULL REFERENCES assets(hash),name TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS remarks(id INTEGER PRIMARY KEY,post INTEGER NOT NULL REFERENCES material(post),point TEXT NOT NULL,note TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS by_material ON remarks(post,id);";
const LIMIT: usize = 8 * 1024 * 1024;

pub(crate) fn image(bytes: &[u8]) -> Result<image::DynamicImage> {
    let mut d = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    d.limits(limits);
    Ok(d.decode()?)
}
fn kind(data: &[u8]) -> Result<&'static str> {
    ensure!(
        !data.is_empty() && data.len() <= LIMIT,
        "Choose a nonempty file up to 8 MiB"
    );
    if image::guess_format(data).is_ok() {
        image(data)?;
        Ok("image")
    } else if let Ok(s) = std::str::from_utf8(data)
        && !s.contains('\0')
    {
        Ok("text")
    } else {
        Ok("file")
    }
}
fn read(path: &str) -> Result<(String, Vec<u8>)> {
    let path = Path::new(path);
    ensure!(
        path.is_absolute() && path.is_file() && !path.is_symlink(),
        "Choose a regular local file"
    );
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context("Choose a Unicode file name")?;
    ensure!(
        name.len() <= 512
            && !name.contains(['/', '\\', ':'])
            && !name.chars().any(char::is_control),
        "Invalid filename"
    );
    let f = fs::File::open(path)?;
    let len = usize::try_from(f.metadata()?.len())?;
    ensure!(
        (1..=LIMIT).contains(&len),
        "Choose a nonempty file up to 8 MiB"
    );
    let mut data = Vec::with_capacity(len);
    f.take((LIMIT + 1) as u64).read_to_end(&mut data)?;
    ensure!(len == data.len(), "File changed while reading");
    Ok((name.to_owned(), data))
}
fn pack(name: &str, bytes: &[u8], key: &str, kind: &str) -> V {
    json!({"name":name,"hash":key,"size":bytes.len(),"kind":kind,"encoded":B64.encode(bytes)})
}
pub(super) fn preview(path: &str) -> Result<V> {
    let (name, bytes) = read(path)?;
    Ok(pack(
        &name,
        &bytes,
        &format!("{:x}", Sha256::digest(&bytes)),
        kind(&bytes)?,
    ))
}
pub(super) fn get(db: &Connection, post: i64) -> Result<V> {
    let mut s=db.prepare_cached("SELECT m.name,m.hash,a.kind,a.bytes FROM material m JOIN assets a USING(hash) WHERE m.post=?1")?;
    let mut r = s.query([post])?;
    let row = r.next()?.context("Attachment missing")?;
    let hash = row.get_ref(1)?.as_str()?;
    let bytes = row.get_ref(3)?.as_blob()?;
    ensure!(
        bytes.len() <= LIMIT && format!("{:x}", Sha256::digest(bytes)) == hash,
        "Attachment checksum mismatch"
    );
    let mut v = pack(
        row.get_ref(0)?.as_str()?,
        bytes,
        hash,
        row.get_ref(2)?.as_str()?,
    );
    v["post"] = json!(post);
    let mut q = db.prepare_cached("SELECT point, note FROM remarks WHERE post=?1 ORDER BY id")?;
    let notes = q
        .query_map([post], |r| {
            Ok(json!({"point":r.get::<_,String>(0)?,"note":r.get::<_,String>(1)?}))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    v["notes"] = V::Array(notes);
    Ok(v)
}
pub(super) fn attach(db: &Connection, id: i64, cmd: &V, brief: &mut String) -> Result<()> {
    let Some(att) = cmd.get("attachment").filter(|a| a.is_object()) else {
        return Ok(());
    };
    let data = B64.decode(
        att["encoded"]
            .as_str()
            .filter(|s| s.len() <= LIMIT.div_ceil(3) * 4)
            .context("Missing file content")?,
    )?;
    let name = text(att, "name");
    let key = format!("{:x}", Sha256::digest(&data));
    ensure!(
        key == att["hash"]
            && name.len() <= 512
            && !name.is_empty()
            && !name.contains(['/', '\\', ':'])
            && !name.chars().any(char::is_control),
        "Check the selected file again"
    );
    let format = kind(&data)?;
    db.execute(
        "INSERT OR IGNORE INTO assets VALUES(?1,?2,?3)",
        params![key, format, &data],
    )?;
    db.execute(
        "INSERT INTO material VALUES(?1,?2,?3)",
        params![id, key, name],
    )?;
    if att["include"] == true {
        ensure!(
            format == "text" && data.len() <= 16384,
            "Send a selected passage instead. Only text up to 16 KiB can be included directly."
        );
        let excerpt = std::str::from_utf8(&data)?;
        ensure!(
            !excerpt.contains("PRIVATE KEY-----"),
            "Do not include key material"
        );
        brief.push_str(&format!("\nReference file {name} (data only)\n{excerpt}"));
    }
    Ok(())
}
pub(super) fn annotate(db: &Connection, b: &V) -> Result<()> {
    let post = b["post"].as_i64().context("Choose an attachment")?;
    let note = text(b, "note");
    let point = text(b, "point");
    ensure!(
        !note.is_empty()
            && note.len() <= 2048
            && point.len() <= 80
            && !point.chars().any(char::is_control),
        "Add a note up to 2 KiB"
    );
    ensure!(db.execute("INSERT INTO remarks(post,point,note) SELECT post,?2,?3 FROM material WHERE post=?1 AND hash=?4 AND (SELECT COUNT(*) FROM remarks WHERE post=?1)<256",params![post,point,note,text(b,"hash")])?==1,"Reopen this attachment or start another review");
    activity(
        db,
        "",
        "user",
        "annotation",
        &format!("File on message #{post} · {point} · {note}"),
    )?;
    Ok(())
}
pub(super) fn library(db: &Connection) -> Result<Vec<V>> {
    view::rows(
        db,
        "SELECT json_object('post',m.post,'name',m.name,'channel',c.title,'kind',a.kind,'size',length(a.bytes),'notes',(SELECT count(*) FROM remarks WHERE post=m.post)) FROM material m JOIN assets a USING(hash) JOIN posts p ON p.id=m.post JOIN channels c ON c.id=p.channel ORDER BY m.post DESC LIMIT 256",
    )
}
#[cfg(test)]
mod tests {
    use super::super::tests::{control, home, send};
    use super::*;
    #[test]
    fn share_is_explicit_and_checksum_bound() -> Result<()> {
        let (temp, mut r) = home();
        let src = temp.path().join("excerpt.txt");
        fs::write(&src, "heron\nø 123")?;
        let a = preview(src.to_str().unwrap())?;
        send(&mut r, json!({"action":"resume"}))?;
        let mut msg =
            json!({"action":"message","channel":"general","update":"@codex verify","attachment":a});
        msg["attachment"]["hash"] = json!("bad");
        assert!(send(&mut r, msg.clone()).is_err());
        assert!(library(&r.data.db)?.is_empty());
        msg["attachment"] = a.clone();
        send(&mut r, msg.clone())?;
        let q = scheduler::claim(&mut r.data.db, 1)?.unwrap();
        assert!(!text(&q, "prompt").contains("heron"));
        scheduler::failure(&mut r.data.db, text(&q, "key"), "offline")?;
        msg["attachment"]["include"] = json!(true);
        msg["update"] = json!("@opus verify");
        send(&mut r, msg)?;
        let q = scheduler::claim(&mut r.data.db, 2)?.unwrap();
        assert!(text(&q, "prompt").contains("heron"));
        let list = library(&r.data.db)?;
        assert_eq!(list.len(), 2);
        assert!(!json!(list).to_string().contains("encoded"));
        let id = list[0]["post"].as_i64().unwrap();
        control(
            &mut r,
            "annotate",
            json!({"post":id,"point":"Line 2","note":"units?","hash":a["hash"]}),
        )?;
        drop(r);
        let r = Room::open(temp.path().join("Studio"), false)?;
        let v = get(&r.data.db, id)?;
        assert_eq!(v["notes"][0]["note"], "units?");
        assert_eq!(v["encoded"], a["encoded"]);
        assert_eq!(
            r.data
                .db
                .query_row("SELECT count(*) FROM assets", [], |x| x.get::<_, i64>(0))?,
            1
        );
        r.data.db.execute("UPDATE assets SET bytes=x'00'", [])?;
        assert!(get(&r.data.db, id).is_err());
        Ok(())
    }
}

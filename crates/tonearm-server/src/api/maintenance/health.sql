-- Build evidence from one consistent catalog snapshot. No filesystem walk,
-- network call or audio decoding on the request path.
WITH info AS MATERIALIZED (
    SELECT t.id,t.file_id,t.album_id,t.artist_id,t.title,t.year,t.duration_ms,
           coalesce(t.disc_number,1) disc,t.track_number number,t.codec,t.lossless,
           t.musicbrainz_recording_id mbid,t.replaygain_track_peak gain_peak,
           f.path,f.dir,f.root_id,f.scanned_at,x.digest,t.album_title,
           g.missing_title,g.incomplete,
           t.artwork_id,w.width,w.height,
           (nullif(trim(t.lyrics),'') IS NOT NULL OR t.cached_lyrics OR coalesce(x.has_lrc,0)) has_lyrics,
           a.peak_db,a.result->>'$.suspiciousCutoffHz' cutoff
    FROM track_details t JOIN files f ON f.id=t.file_id
    LEFT JOIN file_facts x ON x.file_id=t.file_id LEFT JOIN recording_tags g ON g.track_id=t.id
    LEFT JOIN artwork w ON w.id=t.artwork_id LEFT JOIN track_analysis a ON a.track_id=t.id
), numbered AS (
    SELECT *,lag(number,1,0) OVER(PARTITION BY album_id,disc ORDER BY number,id) prev,
        lag(disc,1,0) OVER(PARTITION BY album_id ORDER BY disc,number,id) prior_disc FROM info
), recordings AS (
    SELECT *,lag(id) OVER(PARTITION BY coalesce(nullif(mbid,''),json_array(artist_id,lower(title))) ORDER BY duration_ms,id) prior
    FROM info WHERE NOT coalesce(missing_title,0) AND duration_ms>0
), copies AS (
    SELECT f.id,digest,lag(f.path) OVER(PARTITION BY digest ORDER BY f.path) prior
    FROM files f JOIN file_facts x ON f.id=x.file_id WHERE digest IS NOT NULL
), issues(id,kind,severity,uncertain,evidence,related) AS (
    SELECT id,'incompleteTags','warning',0,
        trim(iif(missing_title,'Missing title. ','')||iif(artist_id IN (SELECT id FROM artists WHERE name='Unknown artist'),'Missing artist. ','')||
          iif(album_title='Unknown album','Missing album.','')),NULL FROM info WHERE incomplete
    UNION ALL SELECT id,'missingLyrics','info',0,'No embedded, sidecar or cached lyrics.',NULL FROM info WHERE NOT has_lyrics
    UNION ALL SELECT id,'missingArtwork','info',0,'No album artwork.',NULL FROM info WHERE artwork_id IS NULL
    UNION ALL SELECT id,'smallArtwork','info',0,printf('%d × %d pixels',width,height),NULL FROM info WHERE min(width,height)<500
    UNION ALL SELECT id,'clipping','warning',1,
        CASE WHEN peak_db IS NOT NULL THEN printf('Measured true peak %.2f dBTP',peak_db)
        ELSE printf('Tagged peak %.4f',gain_peak) END,NULL FROM info WHERE coalesce(peak_db>0,gain_peak>1)
    UNION ALL SELECT id,'possibleLossySource','info',1,printf('Steep spectral cutoff near %d Hz. Mastering can also cause this.',cutoff),NULL
        FROM info WHERE lossless AND cutoff IS NOT NULL
    UNION ALL SELECT id,'trackGap','warning',1,
        iif(number=prev+2,printf('Disc %d, missing track %d',disc,prev+1),printf('Disc %d, missing track numbers %d–%d',disc,prev+1,number-1)),
        NULL FROM numbered WHERE number>prev+1
    UNION ALL SELECT id,'discGap','warning',1,
        iif(disc=prior_disc+2,printf('Missing disc %d',prior_disc+1),printf('Missing disc numbers %d–%d',prior_disc+1,disc-1)),
        NULL FROM numbered WHERE disc>prior_disc+1
    UNION ALL SELECT id,'inconsistentTags','warning',1,printf('Disc %d repeats track number %d',disc,number),NULL FROM numbered WHERE number=prev AND number>0
    UNION ALL SELECT min(id),'inconsistentTags','warning',1,'Album has years '||group_concat(DISTINCT year),NULL FROM info GROUP BY album_id HAVING count(DISTINCT year)>1
    UNION ALL SELECT min(i.id),'duplicateFile','warning',0,'Identical file SHA-256 '||c.digest,c.prior
        FROM copies c JOIN info i ON i.file_id=c.id WHERE c.prior IS NOT NULL GROUP BY c.id
    UNION ALL SELECT i.id,'alternateEncoding','info',1,
        printf('%s and %s, duration difference %d ms, matching %s',i.codec,other.codec,i.duration_ms-other.duration_ms,
            iif(nullif(i.mbid,'') IS NOT NULL,'recording ID','artist and title')),other.path
        FROM recordings i JOIN info other ON other.id=i.prior
        WHERE i.file_id<>other.file_id AND i.digest IS NOT other.digest AND i.duration_ms-other.duration_ms<=2000
), evidence(root_id,dir,path,scanned_at,track,album,album_title,kind,severity,uncertain,detail,related) AS (
    SELECT f.root_id,f.dir,f.path,f.scanned_at,NULL,NULL,NULL,'unreadable','error',0,f.error,NULL FROM files f WHERE f.error IS NOT NULL
    UNION ALL SELECT r.id,rtrim(r.path,'/')||'/',r.path,s.checked_at,NULL,NULL,NULL,'unavailableRoot','error',0,s.issue,NULL
        FROM root_status s JOIN library_roots r ON s.root_id=r.id WHERE s.issue IS NOT NULL
    UNION ALL SELECT i.root_id,i.dir,i.path,i.scanned_at,i.id,i.album_id,i.album_title,m.kind,m.severity,m.uncertain,m.evidence,m.related
        FROM issues m JOIN info i ON i.id=m.id
), selected AS (
    SELECT e.*,substr(e.dir,length(rtrim(r.path,'/'))+2) folder,
        json_array(e.path,e.track,e.kind,e.detail,e.related) identity
    FROM evidence e JOIN library_roots r ON r.id=e.root_id
    WHERE (?1 IS NULL OR e.root_id=?1)
        AND CASE WHEN ?11 THEN rtrim(e.dir,'/')=rtrim(rtrim(r.path,'/')||'/'||?2,'/')
                 ELSE ?2='' OR instr(e.dir,rtrim(r.path,'/')||'/'||?2||'/')=1 END
        AND (?3 IS NULL OR coalesce(e.album,0)=?3) AND (?4 IS NULL OR e.severity=?4) AND (?5 IS NULL OR e.kind=?5)
        AND (?6='' OR instr(lower(e.path||' '||e.detail),lower(?6))>0)
), filtered AS (
    SELECT s.*,d.id IS NOT NULL dismissed FROM selected s LEFT JOIN health_dismissals d ON d.id=s.identity
    WHERE (d.id IS NOT NULL)=?7
)
SELECT CASE ?8 WHEN 'folder' THEN json_array(root_id,rtrim(folder,'/')) WHEN 'album' THEN album
    WHEN 'severity' THEN severity ELSE identity END AS bucket,
    count(*) AS findings,count(*) OVER() AS total,sum(count(*)) OVER() AS affected,
    json_object('id',identity,'rootId',root_id,'path',path,'folder',rtrim(folder,'/'),'scannedAt',scanned_at,
        'trackId',track,'albumId',album,'album',album_title,'kind',kind,'severity',severity,
        'uncertain',json(iif(uncertain,'true','false')),'evidence',detail,'relatedPath',related) AS sample
FROM filtered GROUP BY bucket
ORDER BY min(CASE severity WHEN 'error' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END),findings DESC,bucket
LIMIT ?9 OFFSET ?10

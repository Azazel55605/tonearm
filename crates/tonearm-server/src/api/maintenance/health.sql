-- Keep one read snapshot. Each check reads just its inputs. Keep the
-- library-wide comparisons ahead of folder and album filtering so a
-- duplicate whose original is outside the visible folder still shows up.
WITH positions AS (
    SELECT t.id,t.album_id,coalesce(t.disc_number,m.disc_number,1) disc,
           coalesce(t.track_number,m.track_number) number
    FROM tracks t LEFT JOIN track_matches m ON m.track_id=t.id AND m.album_id=t.album_id
    WHERE (?5 IS NULL OR ?5 IN ('trackGap','discGap','inconsistentTags')) AND (?4 IS NULL OR ?4='warning')
), previous AS (
    SELECT id,disc,number,lag(number,1,0) OVER sequence AS last_number,
        lag(disc,1,0) OVER sequence AS prior_disc
    FROM positions WINDOW sequence AS (PARTITION BY album_id ORDER BY disc,number,id)
), numbered AS (
    SELECT *,iif(disc=prior_disc,last_number,0) prev FROM previous
), recordings AS (
    SELECT t.id,lag(t.id) OVER (
        PARTITION BY coalesce(nullif(t.musicbrainz_recording_id,''),json_array(t.artist_id,lower(t.title)))
        ORDER BY t.duration_ms,t.id) prior,
        nullif(t.musicbrainz_recording_id,'') IS NOT NULL identified
    FROM enriched_tracks t LEFT JOIN recording_tags g ON g.track_id=t.id
    WHERE NOT coalesce(g.missing_title,0) AND t.duration_ms>0
      AND (?5 IS NULL OR ?5='alternateEncoding') AND (?4 IS NULL OR ?4='info')
      AND EXISTS(SELECT 1 FROM file_facts WHERE digest IS NOT NULL)
), copies AS (
    SELECT f.id,digest,lag(f.path) OVER(PARTITION BY digest ORDER BY f.path) prior
    FROM files f JOIN file_facts x ON f.id=x.file_id WHERE digest IS NOT NULL
      AND (?5 IS NULL OR ?5='duplicateFile') AND (?4 IS NULL OR ?4='warning')
), issues(id,kind,severity,uncertain,evidence,related) AS (
    SELECT t.id,'incompleteTags','warning',0,
        trim(iif(g.missing_title,'Missing title. ','')||iif(t.artist_id IN (SELECT id FROM artists WHERE name='Unknown artist'),'Missing artist. ','')||
          iif(a.title='Unknown album','Missing album.','')),NULL
        FROM recording_tags g JOIN tracks t ON t.id=g.track_id JOIN albums a ON a.id=t.album_id WHERE g.incomplete
    UNION ALL SELECT t.id,'missingLyrics','info',0,'No embedded, sidecar or cached lyrics.',NULL
        FROM tracks t LEFT JOIN file_facts x ON x.file_id=t.file_id
        WHERE nullif(trim(t.lyrics),'') IS NULL AND x.lrc_text IS NULL AND NOT coalesce(x.has_lrc,0)
          AND NOT EXISTS(SELECT 1 FROM lyric_cache lc WHERE lc.track_id=t.id AND lc.text IS NOT NULL)
    UNION ALL SELECT t.id,'missingArtwork','info',0,'No album artwork.',NULL
        FROM albums a JOIN tracks t ON t.album_id=a.id WHERE a.artwork_id IS NULL
    UNION ALL SELECT t.id,'smallArtwork','info',0,printf('%d × %d pixels',w.width,w.height),NULL
        FROM albums a JOIN artwork w ON w.id=a.artwork_id JOIN tracks t ON t.album_id=a.id WHERE min(w.width,w.height)<500
    UNION ALL SELECT t.id,'clipping','warning',1,
        CASE WHEN a.peak_db IS NOT NULL THEN printf('Measured true peak %.2f dBTP',a.peak_db)
        ELSE printf('Tagged peak %.4f',t.replaygain_track_peak) END,NULL
        FROM tracks t LEFT JOIN track_analysis a ON a.track_id=t.id WHERE coalesce(a.peak_db>0,t.replaygain_track_peak>1)
    UNION ALL SELECT t.id,'possibleLossySource','info',1,
        printf('Steep spectral cutoff near %d Hz. Mastering can also cause this.',a.result->>'$.suspiciousCutoffHz'),NULL
        FROM track_analysis a JOIN tracks t ON t.id=a.track_id WHERE t.lossless AND a.result->>'$.suspiciousCutoffHz' IS NOT NULL
    UNION ALL SELECT id,'trackGap','warning',1,
        iif(number=prev+2,printf('Disc %d, missing track %d',disc,prev+1),printf('Disc %d, missing track numbers %d–%d',disc,prev+1,number-1)),
        NULL FROM numbered WHERE number>prev+1
    UNION ALL SELECT id,'discGap','warning',1,
        iif(disc=prior_disc+2,printf('Missing disc %d',prior_disc+1),printf('Missing disc numbers %d–%d',prior_disc+1,disc-1)),
        NULL FROM numbered WHERE disc>prior_disc+1
    UNION ALL SELECT id,'inconsistentTags','warning',1,printf('Disc %d repeats track number %d',disc,number),NULL FROM numbered WHERE number=prev AND number>0
    UNION ALL SELECT min(t.id),'inconsistentTags','warning',1,'Album has years '||group_concat(DISTINCT coalesce(t.year,m.year)),NULL
        FROM tracks t LEFT JOIN album_matches m ON m.album_id=t.album_id
        WHERE (?5 IS NULL OR ?5='inconsistentTags') AND (?4 IS NULL OR ?4='warning')
        GROUP BY t.album_id HAVING count(DISTINCT coalesce(t.year,m.year))>1
    UNION ALL SELECT min(i.id),'duplicateFile','warning',0,'Identical file SHA-256 '||c.digest,c.prior
        FROM copies c JOIN tracks i ON i.file_id=c.id WHERE c.prior IS NOT NULL GROUP BY c.id
    UNION ALL SELECT i.id,'alternateEncoding','info',1,
        printf('%s and %s, duration difference %d ms, matching %s',i.codec,other.codec,i.duration_ms-other.duration_ms,
            iif(r.identified,'recording ID','artist and title')),f.path
        FROM recordings r JOIN tracks i ON i.id=r.id JOIN tracks other ON other.id=r.prior
        JOIN files f ON f.id=other.file_id LEFT JOIN file_facts x ON x.file_id=i.file_id LEFT JOIN file_facts y ON y.file_id=other.file_id
        WHERE i.file_id<>other.file_id AND x.digest IS NOT y.digest AND i.duration_ms-other.duration_ms<=2000
    UNION ALL SELECT id,'unreadable','error',0,error,NULL FROM files WHERE error IS NOT NULL
    UNION ALL SELECT root_id,'unavailableRoot','error',0,issue,NULL FROM root_status WHERE issue IS NOT NULL
), matched AS (
    SELECT * FROM issues WHERE (?4 IS NULL OR severity=?4) AND (?5 IS NULL OR kind=?5)
)

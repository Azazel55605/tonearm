locations AS (
    SELECT m.*,m.evidence AS detail,
        CASE m.severity WHEN 'error' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END AS priority,
        r.id root_id,t.id track,t.album_id album,a.title album_title,
        coalesce(f.path,r.path) AS path,coalesce(f.scanned_at,s.checked_at) scanned_at,
        rtrim(coalesce(f.dir,r.path),'/') AS dir,rtrim(r.path,'/') AS base,
        coalesce(substr(f.dir,length(rtrim(r.path,'/'))+2),'') AS folder,
        json_array(coalesce(f.path,r.path),t.id,m.kind,m.evidence,m.related) AS identity
    FROM hits m
    LEFT JOIN tracks t ON m.severity<>'error' AND t.id=m.id
    LEFT JOIN albums a ON a.id=t.album_id
    LEFT JOIN files f ON f.id=iif(m.kind='unreadable',m.id,t.file_id)
    LEFT JOIN root_status s ON m.kind='unavailableRoot' AND s.root_id=m.id
    JOIN library_roots r ON r.id=coalesce(f.root_id,s.root_id)
), filtered AS (
    SELECT * FROM locations
    WHERE (?1 IS NULL OR root_id=?1)
        AND CASE WHEN ?11 THEN dir=rtrim(base||'/'||?2,'/')
                 ELSE ?2='' OR instr(dir||'/',base||'/'||?2||'/')=1 END
        AND (?3 IS NULL OR coalesce(album,0)=?3)
        AND (?6='' OR instr(lower(path||' '||detail),lower(?6))>0)
        AND CASE WHEN EXISTS(SELECT 1 FROM health_dismissals)
            THEN EXISTS(SELECT 1 FROM health_dismissals d WHERE d.id=identity)=?7
            ELSE NOT ?7 END
)

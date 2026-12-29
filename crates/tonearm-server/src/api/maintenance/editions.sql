WITH selected AS MATERIALIZED (
    SELECT t.id,t.album_id,t.artist_id,t.disc_number disc,t.track_number number,t.title,t.codec,t.lossless,t.channels,t.duration_ms,
           t.sample_rate,t.bit_depth,t.bitrate_kbps,t.musicbrainz_recording_id mbid,t.start_ms,t.end_ms,
           x.digest,a.lufs,a.peak_db,a.result->>'$.dynamicRangeDb' dynamics,a.result->>'$.loudnessRangeLu' lra
    FROM track_details t LEFT JOIN file_facts x ON x.file_id=t.file_id LEFT JOIN track_analysis a ON a.track_id=t.id
    WHERE t.album_id IN(SELECT value FROM json_each(?1))
), matches AS (
    SELECT t.id,o.id other,
    CASE WHEN t.digest=o.digest AND t.start_ms=o.start_ms AND t.end_ms IS o.end_ms THEN 'exactFile'
         WHEN abs(t.lufs-o.lufs)>=1.5 OR abs(t.dynamics-o.dynamics)>=2 THEN 'possibleAlternateMaster'
         WHEN t.codec<>o.codec OR t.sample_rate IS NOT o.sample_rate OR t.bit_depth IS NOT o.bit_depth THEN 'possibleAlternateEncoding'
         ELSE 'candidateRecording' END kind
    FROM selected t JOIN selected o ON o.album_id<>t.album_id
    AND ((t.digest=o.digest AND t.start_ms=o.start_ms AND t.end_ms IS o.end_ms)
         OR nullif(t.mbid,'')=o.mbid
         OR (t.title=o.title COLLATE NOCASE AND t.artist_id=o.artist_id AND abs(t.duration_ms-o.duration_ms)<=2000
             AND (t.mbid IS NULL OR o.mbid IS NULL)))
)
SELECT json_object('id',al.id,'title',al.title,'artist',ar.name,'year',al.year,'manual',json(iif(al.release_key LIKE 'manual:%','true','false')),'artworkId',al.artwork_id,
    'loudnessLufs',l.lufs,'truePeakDb',l.peak_db,'tracks',json((
    SELECT json_group_array(json_object(
        'id',t.id,'disc',disc,'number',number,'title',title,'durationMs',duration_ms,'codec',codec,'sampleRate',sample_rate,
        'bitDepth',bit_depth,'channels',channels,'bitrateKbps',bitrate_kbps,'lossless',json(iif(lossless,'true','false')),
        'loudnessLufs',lufs,'truePeakDb',peak_db,'dynamicRangeDb',dynamics,'loudnessRangeLu',lra,
        'matches',json((SELECT json_group_array(json_object('trackId',other,'kind',kind)) FROM matches m WHERE m.id=t.id))
    ) ORDER BY coalesce(disc,1),coalesce(number,1000000),t.id)
    FROM selected t WHERE t.album_id=al.id)))
FROM json_each(?1) i JOIN albums al ON al.id=i.value JOIN artists ar ON ar.id=al.artist_id
LEFT JOIN album_loudness l ON l.album_id=al.id ORDER BY i.key

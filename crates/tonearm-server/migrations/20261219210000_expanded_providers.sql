-- Public catalogues still need explicit opt-in. Registered tracks and artwork
-- use the existing per-account handles and never enter the file scanner.
INSERT INTO providers(provider) VALUES ('sunshine'),('orf'),('ard'),('archive'),('ambient');

DROP VIEW provider_listening_tracks;
CREATE VIEW provider_listening_tracks AS
SELECT id, user_id, json_array(provider,remote_id) AS key, title,
       COALESCE(artist, CASE provider
          WHEN 'tunein' THEN 'TuneIn Radio'
          WHEN 'ytmusic' THEN 'YouTube Music'
          WHEN 'sunshine' THEN 'SUNSHINE LIVE'
          WHEN 'orf' THEN 'ORF Sound'
          WHEN 'ard' THEN 'ARD Sounds'
          WHEN 'archive' THEN 'Internet Archive'
          WHEN 'ambient' THEN 'Ambient sound'
          ELSE provider END) AS artist,
       COALESCE(album,'') AS album
FROM provider_tracks;

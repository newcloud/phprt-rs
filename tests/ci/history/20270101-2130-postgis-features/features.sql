\set ON_ERROR_STOP on
\echo == version
CREATE EXTENSION postgis;
SELECT split_part(postgis_full_version(), ' ', 1) AS version,
       postgis_full_version() LIKE '%GEOS=%' AS has_geos,
       postgis_full_version() LIKE '%PROJ=%' AS has_proj,
       postgis_full_version() LIKE '%LIBXML=%' AS has_libxml,
       postgis_full_version() LIKE '%LIBJSON=%' AS has_libjson,
       postgis_full_version() LIKE '%LIBPROTOBUF=%' AS has_protobuf,
       postgis_full_version() LIKE '%RASTER%' AS has_raster,
       postgis_full_version() LIKE '%SFCGAL%' AS has_sfcgal;
\echo == geometry_types_io
SELECT ST_GeometryType(ST_GeomFromText('POINT(1 2)')) AS point,
       ST_GeometryType(ST_GeomFromText('LINESTRING(0 0,1 1)')) AS line,
       ST_GeometryType(ST_GeomFromText('POLYGON((0 0,1 0,1 1,0 1,0 0))')) AS poly,
       ST_GeometryType(ST_GeomFromText('MULTIPOINT((0 0),(1 1))')) AS mp,
       ST_GeometryType(ST_GeomFromText('GEOMETRYCOLLECTION(POINT(0 0),LINESTRING(0 0,1 1))')) AS gc;
SELECT ST_AsEWKT(ST_SetSRID(ST_MakePoint(1,2),4326)) = 'SRID=4326;POINT(1 2)' AS ewkt,
       length(encode(ST_AsEWKB(ST_SetSRID(ST_MakePoint(1,2),4326)),'hex')) > 0 AS ewkb,
       ST_SRID(ST_GeomFromEWKT('SRID=4326;POINT(1 2)')) = 4326 AS srid;
\echo == geos
SELECT round(ST_Distance(ST_GeomFromText('POINT(0 0)'), ST_GeomFromText('POINT(3 4)'))::numeric, 6) = 5 AS distance;
SELECT ST_Area(ST_Intersection(ST_GeomFromText('POLYGON((0 0,2 0,2 2,0 2,0 0))'), ST_GeomFromText('POLYGON((1 1,3 1,3 3,1 3,1 1))'))) = 1 AS intersection;
SELECT ST_Contains(ST_GeomFromText('POLYGON((0 0,2 0,2 2,0 2,0 0))'), ST_GeomFromText('POINT(1 1)')) AS contains;
SELECT ST_IsValid(ST_GeomFromText('POLYGON((0 0,1 0,1 1,0 1,0 0))')) AS valid;
SELECT ST_AsText(ST_Centroid(ST_GeomFromText('LINESTRING(0 0,2 0)'))) = 'POINT(1 0)' AS centroid;
SELECT ST_GeometryType(ST_ConvexHull(ST_GeomFromText('MULTIPOINT((0 0),(2 0),(0 2))'))) = 'ST_Polygon' AS convex_hull;
SELECT ST_AsText(ST_Simplify(ST_GeomFromText('LINESTRING(0 0,1 0.1,2 0,3 0.1,4 0)'), 0.2)) = 'LINESTRING(0 0,4 0)' AS simplify;
SELECT ST_NumGeometries(ST_Buffer(ST_GeomFromText('POINT(0 0)'), 1, 8)) = 1 AS buffer;
SELECT count(*) = 1 AS delaunay_ok FROM ST_DelaunayTriangles(ST_GeomFromText('POLYGON((0 0,2 0,2 2,0 2,0 0))'), 0.0, 1);
SELECT count(*) >= 1 AS voronoi_ok FROM ST_VoronoiPolygons(ST_GeomFromText('MULTIPOINT((0 0),(2 0),(1 2))'));
\echo == proj
SELECT ST_AsText(ST_Transform(ST_SetSRID(ST_MakePoint(0,0),4326),3857)) = 'POINT(0 0)' AS transform_3857;
SELECT round(ST_X(ST_Transform(ST_SetSRID(ST_MakePoint(12.5,41.9),4326),32633))::numeric, 1) BETWEEN 292624 AND 292626 AS transform_32633;
SELECT round(ST_DistanceSphere(ST_GeomFromEWKT('SRID=4326;POINT(0 0)'), ST_GeomFromEWKT('SRID=4326;POINT(0 1)'))::numeric, 2) BETWEEN 111190 AND 111200 AS distance_sphere;
SELECT round(ST_Distance(ST_GeogFromText('SRID=4326;POINT(0 0)'), ST_GeogFromText('SRID=4326;POINT(0 1)'))::numeric, 2) BETWEEN 110570 AND 110580 AS geography_distance;
\echo == json
SELECT ST_AsGeoJSON(ST_GeomFromText('POINT(1 2)')) LIKE '%"coordinates":[1,2]%' AS as_geojson;
SELECT ST_AsText(ST_GeomFromGeoJSON('{"type":"Point","coordinates":[1,2]}')) = 'POINT(1 2)' AS from_geojson;
\echo == xml
SELECT ST_AsText(ST_GeomFromGML('<gml:Point xmlns:gml="http://www.opengis.net/gml"><gml:coordinates>1,2</gml:coordinates></gml:Point>')) = 'POINT(1 2)' AS from_gml;
SELECT length(ST_AsGML(ST_SetSRID(ST_MakePoint(1,2),4326))) > 0 AS as_gml;
SELECT ST_AsText(ST_GeomFromKML('<Point><coordinates>1,2</coordinates></Point>')) = 'POINT(1 2)' AS from_kml;
SELECT length(ST_AsKML(ST_SetSRID(ST_MakePoint(1,2),4326))) > 0 AS as_kml;
\echo == protobuf
CREATE TEMP TABLE mvt_data (id int, geom geometry);
INSERT INTO mvt_data VALUES (1, ST_SetSRID(ST_MakePoint(0.5,0.5),4326));
SELECT length(ST_AsMVT(q, 'layer', 4096, 'geom')) > 0 AS mvt_ok FROM (SELECT ST_AsMVTGeom(ST_Transform(geom,3857), ST_TileEnvelope(0,0,0)) AS geom FROM mvt_data) q;
SELECT length(ST_AsGeobuf(q, 'g')) > 0 AS geobuf_ok FROM (SELECT ST_Transform(geom,3857) AS g FROM mvt_data) q;
\echo == gist
CREATE TABLE gist_data (id int, geom geometry(Point,4326));
INSERT INTO gist_data VALUES (1, ST_SetSRID(ST_MakePoint(0,0),4326)), (2, ST_SetSRID(ST_MakePoint(10,10),4326));
CREATE INDEX gist_data_geom ON gist_data USING gist(geom);
SET enable_seqscan = off;
SELECT id FROM gist_data WHERE geom && ST_MakeEnvelope(-1,-1,1,1,4326) ORDER BY id;
SELECT id FROM gist_data WHERE ST_DWithin(geom, ST_SetSRID(ST_MakePoint(0,0),4326), 1) ORDER BY id;
RESET enable_seqscan;
\echo == address_standardizer
CREATE EXTENSION address_standardizer;
CREATE EXTENSION address_standardizer_data_us;
SELECT count(*) = 1 AS parse_address_ok FROM parse_address('123 Main St, Springfield, IL 62704');
SELECT (standardize_address('us_lex', 'us_gaz', 'us_rules', '123 Main St, Springfield, IL 62704')).house_num = '123' AS standardize_address_ok;
\echo == topology
CREATE EXTENSION postgis_topology;
SELECT CreateTopology('topo_test', 4326) IS NOT NULL AS create_topology_ok;
SELECT topology.ST_AddIsoNode('topo_test', NULL, ST_SetSRID(ST_MakePoint(0,0),4326)) = 1 AS add_iso_node_ok;
SELECT count(*) = 1 AS topology_row_ok FROM topology.topology WHERE name='topo_test';
\echo == tiger
CREATE EXTENSION fuzzystrmatch;
CREATE EXTENSION postgis_tiger_geocoder;
SELECT (normalize_address('123 Main St, Springfield, IL 62704')).address = '123' AS tiger_normalize_ok;
\echo == all_done

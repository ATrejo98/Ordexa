-- Migración 0007: Catálogo de Sectorización Operativa ENSE y Adyacencias
ALTER TABLE work_orders ADD COLUMN IF NOT EXISTS sectorization TEXT;

CREATE TABLE IF NOT EXISTS neighborhood_sectors (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    colonia_raw TEXT NOT NULL,
    colonia_clean TEXT NOT NULL,
    sector_code TEXT NOT NULL,
    comparison_name TEXT,
    base_code TEXT NOT NULL DEFAULT 'SPS',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_neighborhood_sectors_clean ON neighborhood_sectors(colonia_clean);
CREATE INDEX IF NOT EXISTS idx_neighborhood_sectors_code ON neighborhood_sectors(sector_code);

-- Tabla de Sectores Operativos y Adyacencias para Sugerencia Inteligente de Rutas
CREATE TABLE IF NOT EXISTS sector_adjacencies (
    sector_code TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    base_code TEXT NOT NULL DEFAULT 'SPS',
    adjacent_codes TEXT[] NOT NULL
);

INSERT INTO sector_adjacencies (sector_code, name, base_code, adjacent_codes) VALUES
('SPS-S01', 'Nor-Oeste Extremo (Armenta / Zapotal / Fesitranh)', 'SPS', ARRAY['SPS-S02', 'SPS-S03']),
('SPS-S02', 'Nor-Oeste Residencial (Álamos / Stibys / Casa Maya)', 'SPS', ARRAY['SPS-S01', 'SPS-S03', 'SPS-S04']),
('SPS-S03', 'Nor-Este (El Roble / Tara / Bográn)', 'SPS', ARRAY['SPS-S01', 'SPS-S02', 'SPS-S04', 'SPS-S06']),
('SPS-S04', 'Norte Centro (Universidad / Bermejo / Los Laureles)', 'SPS', ARRAY['SPS-S02', 'SPS-S03', 'SPS-S05', 'SPS-S06']),
('SPS-S05', 'Centro-Oeste (Guamilito / Río Piedras / Juan Lindo / Zerón)', 'SPS', ARRAY['SPS-S04', 'SPS-S06', 'SPS-S07']),
('SPS-S06', 'Centro-Norte (Guadalupe / Ideal / Morazán / Barandillas)', 'SPS', ARRAY['SPS-S03', 'SPS-S04', 'SPS-S05', 'SPS-S07', 'SPS-S08']),
('SPS-S07', 'Centro Urbano (El Benque / Primavera / Altiplano)', 'SPS', ARRAY['SPS-S05', 'SPS-S06', 'SPS-S08', 'SPS-S09']),
('SPS-S08', 'Centro-Sur (Medina / Cabañas / Montefresco / Aurora)', 'SPS', ARRAY['SPS-S06', 'SPS-S07', 'SPS-S09', 'SPS-S10']),
('SPS-S09', 'Sur-Oeste (15 Septiembre / Chamelecón / Panting / Montebello)', 'SPS', ARRAY['SPS-S07', 'SPS-S08', 'SPS-S10']),
('SPS-S10', 'Sur-Este (Satélite / Ciudad Nueva / San Pedro / Pradera)', 'SPS', ARRAY['SPS-S08', 'SPS-S09', 'SPS-S11']),
('SPS-S11', 'Este Troncal (Calpules / M.A. Pavón / Del Valle / Agua Prieta)', 'SPS', ARRAY['SPS-S10', 'SPS-S12', 'LIMA-S01']),
('SPS-S12', 'El Carmen (El Carmen / Villas Paraíso / Salamanca)', 'SPS', ARRAY['SPS-S11', 'SPS-S13']),
('SPS-S13', 'Jucutuma / Tikamaya (Jucutuma / Sitradima / Arenales)', 'SPS', ARRAY['SPS-S12', 'LIMA-S01']),
('LIMA-S01', 'La Lima / Aeropuerto (La Planeta / Brizas Aeropuerto)', 'SPS', ARRAY['SPS-S11', 'SPS-S13'])
ON CONFLICT (sector_code) DO UPDATE SET 
    name = EXCLUDED.name,
    adjacent_codes = EXCLUDED.adjacent_codes;

-- Insertar reglas de mapeo de colonias
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BASE AEREA', 'BASE AEREA', 'LIMA-S01', 'BASE AEREA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BRIZAS DEL AEROPUERTO', 'BRIZAS DEL AEROPUERTO', 'LIMA-S01', 'BRIZAS DEL AEROPUERTO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CASAS NUEVAS', 'CASAS NUEVAS', 'LIMA-S01', 'CASAS NUEVAS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CELEO GONZALES', 'CELEO GONZALES', 'LIMA-S01', 'CELEO GONZALES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CELEO GONZALES #1', 'CELEO GONZALES 1', 'LIMA-S01', 'CELEO GONZALES #1', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CELEO GONZALES #2', 'CELEO GONZALES 2', 'LIMA-S01', 'CELEO GONZALES #2', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CIUDAD PLANETA #1', 'CIUDAD PLANETA 1', 'LIMA-S01', 'CIUDAD PLANETA #1', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CIUDAD PLANETA #2', 'CIUDAD PLANETA 2', 'LIMA-S01', 'CIUDAD PLANETA #2', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  CERRITO LINDO', 'CERRITO LINDO', 'LIMA-S01', 'COLONIA CERRITO LINDO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA JERUSALEM S.P.S', 'JERUSALEM S P S', 'LIMA-S01', 'COLONIA JERUSALEM S.P.S', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - EL ROSARIO', 'EL ROSARIO', 'LIMA-S01', 'EL ROSARIO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - INDEPENDECIA', 'INDEPENDECIA', 'LIMA-S01', 'INDEPENDECIA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - JERUSALEN', 'JERUSALEN', 'LIMA-S01', 'JERUSALEN', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - KITUR', 'KITUR', 'LIMA-S01', 'KITUR', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LA CEIBITA', 'LA CEIBITA', 'LIMA-S01', 'LA CEIBITA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LA PLANETA', 'LA PLANETA', 'LIMA-S01', 'LA PLANETA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LA VIRTUD', 'LA VIRTUD', 'LIMA-S01', 'LA VIRTUD', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - MI REY', 'MI REY', 'LIMA-S01', 'MI REY', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - PALMERAS', 'PALMERAS', 'LIMA-S01', 'PALMERAS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  VILLAS SAN FERNANDO', 'VILLAS SAN FERNANDO', 'LIMA-S01', 'RESIDENCIAL VILLAS SAN FERNANDO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SAN FERNANDO', 'SAN FERNANDO', 'LIMA-S01', 'SAN FERNANDO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SAN FRANCISCO', 'SAN FRANCISCO', 'LIMA-S01', 'SAN FRANCISCO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VILLAS DEL AEROPUERTO', 'VILLAS DEL AEROPUERTO', 'LIMA-S01', 'VILLAS DEL AEROPUERTO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  VALLE ENCANTADO', 'VALLE ENCANTADO', 'SPS-S02', 'RESIDENCIAL VALLE ENCANTADO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - ARMENTA', 'ARMENTA', 'SPS-S01', 'ARMENTA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CAMPISA', 'CAMPISA', 'SPS-S01', 'CAMPISA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CASTAÑOS DE S.P.S', 'CASTANOS DE S P S', 'SPS-S01', 'CASTAÑOS DE S.P.S', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  ALTOS DE SULA', 'ALTOS DE SULA', 'SPS-S01', 'COLONIA ALTOS DE SULA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  EL RETIRO', 'EL RETIRO', 'SPS-S01', 'COLONIA EL RETIRO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  FESITRANH', 'FESITRANH', 'SPS-S01', 'COLONIA FESITRANH', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  PRIETO', 'PRIETO', 'SPS-S01', 'COLONIA PRIETO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - EL ZAPOTAL', 'EL ZAPOTAL', 'SPS-S01', 'EL ZAPOTAL', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - JUAN RAMON MOLINA', 'JUAN RAMON MOLINA', 'SPS-S01', 'JUAN RAMON MOLINA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LAS MERCEDES', 'LAS MERCEDES', 'SPS-S01', 'LAS MERCEDES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - MONTE ALEGRE', 'MONTE ALEGRE', 'SPS-S01', 'MONTE ALEGRE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - PINOS - FESITRAN', 'PINOS - FESITRAN', 'SPS-S01', 'PINOS - FESITRAN', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - QUINTAS SAN ISIDRO', 'QUINTAS SAN ISIDRO', 'SPS-S01', 'QUINTAS SAN ISIDRO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RANCHO TARA', 'RANCHO TARA', 'SPS-S01', 'RANCHO TARA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  CIUDAD MAYA', 'CIUDAD MAYA', 'SPS-S01', 'RESIDENCIAL CIUDAD MAYA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  NOVA', 'NOVA', 'SPS-S01', 'RESIDENCIAL NOVA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL RANCHO SAN MANUEL', 'RANCHO SAN MANUEL', 'SPS-S01', 'RESIDENCIAL RANCHO SAN MANUEL', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RIO BLANCO', 'RIO BLANCO', 'SPS-S01', 'RIO BLANCO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SANTA MONICA', 'SANTA MONICA', 'SPS-S01', 'SANTA MONICA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VERACRUZ - FESITRAN', 'VERACRUZ - FESITRAN', 'SPS-S01', 'VERACRUZ - FESITRAN', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VILLAS DEL BOSQUE', 'VILLAS DEL BOSQUE', 'SPS-S01', 'VILLAS DEL BOSQUE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VILLAS DEL CAMPO', 'VILLAS DEL CAMPO', 'SPS-S01', 'VILLAS DEL CAMPO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLVISULA', 'COLVISULA', 'SPS-S02', 'COLVISULA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LA AMISTAD', 'LA AMISTAD', 'SPS-S02', 'LA AMISTAD', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LOS ALAMOS', 'LOS ALAMOS', 'SPS-S02', 'LOS ALAMOS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  CEDROS', 'CEDROS', 'SPS-S02', 'RESIDENCIAL CEDROS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL CASA MAYA 3', 'CASA MAYA 3', 'SPS-S02', 'RESIDENCIAL CASA MAYA 3', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SITRAUNA', 'SITRAUNA', 'SPS-S02', 'SITRAUNA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - STIBYS', 'STIBYS', 'SPS-S02', 'STIBYS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VILLAS MATILDA', 'VILLAS MATILDA', 'SPS-S02', 'VILLAS MATILDA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BOGRÁN', 'BOGRAN', 'SPS-S03', 'BOGRÁN', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BORDO BRISAS DEL CAMPO', 'BORDO BRISAS DEL CAMPO', 'SPS-S03', 'BORDO BRISAS DEL CAMPO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BRISAS DE EXPOCENTRO', 'BRISAS DE EXPOCENTRO', 'SPS-S03', 'BRISAS DE EXPOCENTRO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BRISAS DEL MERENDON', 'BRISAS DEL MERENDON', 'SPS-S03', 'BRISAS DEL MERENDON', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BUENOS AIRES', 'BUENOS AIRES', 'SPS-S03', 'BUENOS AIRES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  EL ROBLE', 'EL ROBLE', 'SPS-S03', 'COLONIA EL ROBLE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  TARA', 'TARA', 'SPS-S03', 'COLONIA TARA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  EL BOSQUE', 'EL BOSQUE', 'SPS-S03', 'RESIDENCIAL EL BOSQUE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SITRA ALUS', 'SITRA ALUS', 'SPS-S03', 'SITRA ALUS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BARRIO  EL PLAYON', 'EL PLAYON', 'SPS-S04', 'BARRIO EL PLAYON', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  BERMEJO', 'BERMEJO', 'SPS-S04', 'COLONIA BERMEJO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  UNIVERSIDAD', 'UNIVERSIDAD', 'SPS-S04', 'COLONIA UNIVERSIDAD', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LOS LAURELES', 'LOS LAURELES', 'SPS-S04', 'LOS LAURELES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VILLAS DEL SOL', 'VILLAS DEL SOL', 'SPS-S04', 'VILLAS DEL SOL', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BARRIO SANTA ANA', 'SANTA ANA', 'SPS-S05', 'BARRIO SANTA ANA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BORDO BELLA VISTA', 'BORDO BELLA VISTA', 'SPS-S05', 'BORDO BELLA VISTA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  JUAN LINDO', 'JUAN LINDO', 'SPS-S05', 'COLONIA JUAN LINDO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA ZERON', 'ZERON', 'SPS-S05', 'COLONIA ZERON', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - GRACIAS A DIOS', 'GRACIAS A DIOS', 'LIMA-S01', 'GRACIAS A DIOS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - GUAMILITO', 'GUAMILITO', 'SPS-S05', 'GUAMILITO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RIO DE PIEDRAS', 'RIO DE PIEDRAS', 'SPS-S05', 'RIO DE PIEDRAS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BARRIO  LAS FLORES', 'LAS FLORES', 'SPS-S06', 'BARRIO LAS FLORES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BARRIO MORAZAN', 'MORAZAN', 'SPS-S06', 'BARRIO MORAZAN', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  GUADALUPE', 'GUADALUPE', 'SPS-S06', 'COLONIA GUADALUPE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  IDEAL', 'IDEAL', 'SPS-S06', 'COLONIA IDEAL', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  ANDALUCIA', 'ANDALUCIA', 'SPS-S06', 'RESIDENCIAL ANDALUCIA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - UNIVERSAL', 'UNIVERSAL', 'SPS-S06', 'UNIVERSAL', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VILLA FLORENCIA', 'VILLA FLORENCIA', 'SPS-S06', 'VILLA FLORENCIA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  PRIMAVERA', 'PRIMAVERA', 'SPS-S07', 'COLONIA PRIMAVERA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - EL BENQUE', 'EL BENQUE', 'SPS-S07', 'EL BENQUE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - AURORA', 'AURORA', 'SPS-S08', 'AURORA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BARRIO CABAÑAS', 'CABANAS', 'SPS-S08', 'BARRIO CABAÑAS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BARRIO MEDINA', 'MEDINA', 'SPS-S08', 'BARRIO MEDINA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  MONTEFRESCO', 'MONTEFRESCO', 'SPS-S08', 'COLONIA MONTEFRESCO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  VALLE DE SULA #2', 'VALLE DE SULA 2', 'SPS-S08', 'COLONIA VALLE DE SULA #2', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CONCEPCION', 'CONCEPCION', 'SPS-S08', 'CONCEPCION', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - PASTOR ZELAYA', 'PASTOR ZELAYA', 'SPS-S08', 'PASTOR ZELAYA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VALLE DE SULA #1', 'VALLE DE SULA 1', 'SPS-S08', 'VALLE DE SULA #1', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - 10 DE SEPTIEMBRE', '10 DE SEPTIEMBRE', 'SPS-S09', '10 DE SEPTIEMBRE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - 15 DE SEPTIEMBRE', '15 DE SEPTIEMBRE', 'SPS-S09', '15 DE SEPTIEMBRE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - EBENEZER', 'EBENEZER', 'SPS-S09', 'EBENEZER', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LAS ACACIAS', 'LAS ACACIAS', 'SPS-S09', 'LAS ACACIAS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LAURELES', 'LAURELES', 'SPS-S09', 'LAURELES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LOSUSA', 'LOSUSA', 'SPS-S09', 'LOSUSA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - PANTING', 'PANTING', 'SPS-S09', 'PANTING', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - PROVIDENCIA', 'PROVIDENCIA', 'SPS-S09', 'PROVIDENCIA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  MONTEBELLO', 'MONTEBELLO', 'SPS-S09', 'RESIDENCIAL MONTEBELLO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  PALOS VERDES', 'PALOS VERDES', 'SPS-S09', 'RESIDENCIAL PALOS VERDES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SAN ANTONIO', 'SAN ANTONIO', 'SPS-S09', 'SAN ANTONIO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SUYAPA', 'SUYAPA', 'SPS-S09', 'SUYAPA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  CIUDAD NUEVA', 'CIUDAD NUEVA', 'SPS-S10', 'COLONIA CIUDAD NUEVA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  MUNICIPAL', 'MUNICIPAL', 'SPS-S10', 'COLONIA MUNICIPAL', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  PERIODISTA', 'PERIODISTA', 'SPS-S10', 'COLONIA PERIODISTA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  SAN PEDRO', 'SAN PEDRO', 'SPS-S10', 'COLONIA SAN PEDRO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - EL ESTADIO', 'EL ESTADIO', 'SPS-S10', 'EL ESTADIO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - LUISIANA', 'LUISIANA', 'SPS-S10', 'LUISIANA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - MI NUEVA ESPERANZA', 'MI NUEVA ESPERANZA', 'SPS-S10', 'MI NUEVA ESPERANZA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - NUEVO PARAISO', 'NUEVO PARAISO', 'SPS-S10', 'NUEVO PARAISO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - PERFECTO VASQUEZ', 'PERFECTO VASQUEZ', 'SPS-S10', 'PERFECTO VASQUEZ', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - PRADERA', 'PRADERA', 'SPS-S10', 'PRADERA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - REPARTO LEMPIRA', 'REPARTO LEMPIRA', 'SPS-S10', 'REPARTO LEMPIRA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  EL PARAISO', 'EL PARAISO', 'SPS-S09', 'RESIDENCIAL EL PARAISO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  SAN CARLOS DE SULA #2', 'SAN CARLOS DE SULA 2', 'SPS-S10', 'RESIDENCIAL SAN CARLOS DE SULA #2', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SAN JOSE DE SULA #1', 'SAN JOSE DE SULA 1', 'SPS-S10', 'SAN JOSE DE SULA #1', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SAN ROBERTO DE SULA', 'SAN ROBERTO DE SULA', 'SPS-S10', 'SAN ROBERTO DE SULA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SATELITE', 'SATELITE', 'SPS-S10', 'SATELITE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VILLAS ERNESTINA', 'VILLAS ERNESTINA', 'SPS-S10', 'VILLAS ERNESTINA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VILLEDA MORALES', 'VILLEDA MORALES', 'SPS-S10', 'VILLEDA MORALES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - 15 DE OCTUBRE', '15 DE OCTUBRE', 'SPS-S11', '15 DE OCTUBRE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - AGUA PRIETA', 'AGUA PRIETA', 'SPS-S11', 'AGUA PRIETA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CALPULES', 'CALPULES', 'SPS-S11', 'CALPULES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - MIGUEL ANGEL PAVON', 'MIGUEL ANGEL PAVON', 'SPS-S11', 'MIGUEL ANGEL PAVON', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  DEL VALLE', 'DEL VALLE', 'SPS-S11', 'RESIDENCIAL DEL VALLE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - VALLE ESCONDIDO', 'VALLE ESCONDIDO', 'SPS-S11', 'VALLE ESCONDIDO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BORDO EL LIMONAR', 'BORDO EL LIMONAR', 'SPS-S12', 'BORDO EL LIMONAR', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  EL CARMEN', 'EL CARMEN', 'SPS-S12', 'COLONIA EL CARMEN', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - PAMPLONA SECTOR SALAMANCA', 'PAMPLONA SECTOR SALAMANCA', 'SPS-S12', 'PAMPLONA SECTOR SALAMANCA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL VILLAS DEL PARAISO', 'VILLAS DEL PARAISO', 'SPS-S12', 'RESIDENCIAL VILLAS DEL PARAISO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SALAMANCA', 'SALAMANCA', 'SPS-S12', 'SALAMANCA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - BOSQUES DE JUCUTUMA', 'BOSQUES DE JUCUTUMA', 'SPS-S13', 'BOSQUES DE JUCUTUMA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - CEMCOL', 'CEMCOL', 'SPS-S13', 'CEMCOL', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  GUIFARRO', 'GUIFARRO', 'SPS-S13', 'COLONIA GUIFARRO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  MANUEL PEDROSA', 'MANUEL PEDROSA', 'SPS-S13', 'COLONIA MANUEL PEDROSA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA  TIKAMAYA', 'TIKAMAYA', 'SPS-S13', 'COLONIA TIKAMAYA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA ARENALES', 'ARENALES', 'SPS-S13', 'COLONIA ARENALES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA ARTAMIZALEZ', 'ARTAMIZALEZ', 'SPS-S13', 'COLONIA ARTAMIZALEZ', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - COLONIA LARIOS SILVA', 'LARIOS SILVA', 'SPS-S13', 'COLONIA LARIOS SILVA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - JOSE MANUEL ARRIAGA', 'JOSE MANUEL ARRIAGA', 'SPS-S13', 'JOSE MANUEL ARRIAGA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - MI NUEVA INVERSION', 'MI NUEVA INVERSION', 'SPS-S13', 'MI NUEVA INVERSION', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - REAL DEL CAMPO', 'REAL DEL CAMPO', 'SPS-S13', 'REAL DEL CAMPO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  ALABAMA', 'ALABAMA', 'SPS-S13', 'RESIDENCIAL ALABAMA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  ALTAMIZALES', 'ALTAMIZALES', 'SPS-S13', 'RESIDENCIAL ALTAMIZALES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  LOMAS SANTA FE', 'LOMAS SANTA FE', 'SPS-S13', 'RESIDENCIAL LOMAS SANTA FE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  SANTA FE', 'SANTA FE', 'SPS-S13', 'RESIDENCIAL SANTA FE', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - RESIDENCIAL  VILLAS NORMA', 'VILLAS NORMA', 'SPS-S13', 'RESIDENCIAL VILLAS NORMA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SAN JOSE DEL BOQUERON', 'SAN JOSE DEL BOQUERON', 'SPS-S13', 'SAN JOSE DEL BOQUERON', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SECTRO CEMCOL', 'SECTRO CEMCOL', 'SPS-S13', 'SECTRO CEMCOL', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SPS - SITRADIMA', 'SITRADIMA', 'SPS-S13', 'SITRADIMA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COL. ALTIPLANO', 'ALTIPLANO', 'SPS-S07', 'COL. ALTIPLANO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COL. BARANDILLAS', 'BARANDILLAS', 'SPS-S06', 'COL. BARANDILLAS', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COL. PERIODISTA', 'PERIODISTA', 'SPS-S11', 'COL. PERIODISTA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COL.ARTAMIZALEZ', 'COL ARTAMIZALEZ', 'SPS-S13', 'COL.ARTAMIZALEZ', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('RES.VILLAS DEL PARAISO', 'RES VILLAS DEL PARAISO', 'SPS-S12', 'RES.VILLAS DEL PARAISO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COL.LARIOS SILVA', 'COL LARIOS SILVA', 'SPS-S13', 'COL.LARIOS SILVA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COL.GUIFARRO', 'COL GUIFARRO', 'SPS-S13', 'COL.GUIFARRO', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COL. MUNICIPAL', 'MUNICIPAL', 'SPS-S11', 'COL. MUNICIPAL', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COLOMBIA', 'COLOMBIA', 'SPS-S05', 'COLOMBIA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('RES. NOVA', 'NOVA', 'SPS-S02', 'RES. NOVA', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COL.ARENALES', 'COL ARENALES', 'SPS-S13', 'COL.ARENALES', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('COL.JERUSALEM S.P.S', 'COL JERUSALEM S P S', 'LIMA-S01', 'COL.JERUSALEM S.P.S', 'SPS')
ON CONFLICT DO NOTHING;
INSERT INTO neighborhood_sectors (colonia_raw, colonia_clean, sector_code, comparison_name, base_code)
VALUES ('SAN CRISTOBAL', 'SAN CRISTOBAL', 'SPS-S06', 'SAN CRISTOBAL', 'SPS')
ON CONFLICT DO NOTHING;

-- Backfill de sectorización automática para órdenes existentes
UPDATE work_orders wo
SET sectorization = ns.sector_code
FROM (
    SELECT DISTINCT ON (colonia_clean) colonia_clean, sector_code
    FROM neighborhood_sectors
    ORDER BY colonia_clean, LENGTH(colonia_clean) DESC
) ns
WHERE wo.sectorization IS NULL
  AND (
    UPPER(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(COALESCE(wo.colonia, ''), 'COL.', ''), 'RES.', ''), 'BARRIO', ''), 'COLONIA', ''), 'RESIDENCIAL', '')) ILIKE '%' || ns.colonia_clean || '%'
    OR ns.colonia_clean ILIKE '%' || UPPER(TRIM(COALESCE(wo.colonia, ''))) || '%'
  );

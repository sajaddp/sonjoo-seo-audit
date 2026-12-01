"""Read the actual CSV cells or XLSX extraction sheet downloaded by Playwright."""
import csv
import json
import posixpath
import re
import sys
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path


def xlsx(filename):
    with zipfile.ZipFile(filename) as workbook:
        def xml(path):
            return ET.fromstring(workbook.read(path))

        sheets = xml('xl/workbook.xml')
        sheet = next(sheet for sheet in sheets.findall('.//{*}sheet') if sheet.get('name') == 'Custom extraction')
        relationship_id = next(value for key, value in sheet.attrib.items() if key.endswith('}id'))
        relationships = xml('xl/_rels/workbook.xml.rels')
        target = next(item.get('Target') for item in relationships if item.get('Id') == relationship_id)
        path = target.lstrip('/') if target.startswith('/') else posixpath.normpath(f'xl/{target}')
        sheet_xml = xml(path)
        assert sheet_xml.find('{*}autoFilter') is not None, 'The extraction worksheet should remain filterable'
        assert not sheet_xml.findall('.//{*}f'), 'Extracted text must never be an Excel formula'
        strings = []
        if 'xl/sharedStrings.xml' in workbook.namelist():
            strings = [
                ''.join(text.text or '' for text in item.findall('.//{*}t'))
                for item in xml('xl/sharedStrings.xml')
            ]

        def cells(row):
            values = {}
            for cell in row:
                address = re.match('[A-Z]+', cell.get('r')).group()
                kind = cell.get('t')
                value = cell.findtext('{*}v')
                if kind == 'inlineStr':
                    value = ''.join(text.text or '' for text in cell.findall('.//{*}t'))
                elif kind == 's':
                    value = strings[int(value)]
                values[address] = value
            return values

        header, *rows = map(cells, sheet_xml.findall('.//{*}sheetData/{*}row'))
        return [{label: row.get(column) for column, label in header.items()} for row in rows]


path = Path(sys.argv[1])
if path.suffix == '.xlsx':
    result = xlsx(path)
else:
    with path.open(encoding='utf-8-sig', newline='') as source:
        result = list(csv.DictReader(source))
print(json.dumps(result, ensure_ascii=False))

# Read what an IFC file says about each element

- Status: Done. Nick asked for IFC-03 and IFC-05 to be planned and built together
- Owner: Nick with Claude
- Epic: [IFC](../../backlog/ifc.md)
- Links: [ADR 0009](../../decisions/0009-read-ifc-with-ifc-lite.md)

## Goal

Everything IFC-06 needs besides shape: `product_properties` returns each product's element type,
material, specified properties and `GlobalId`, ready to attach to an entity. The sample house's
floor reads as a slab of `concrete_reinforced_in-situ` with fire rating REI30, in all three
schemas, natively and in Chrome.

## Research

- `basil-ifc` listed products and storeys, and nothing else about them. ifc-lite decodes
  records and resolves units, but has no property API (ADR 0009).
- A property can come from the element or from its type. In the sample house the floor's type
  says REI60 and the floor itself REI30. IFC's rule is that the element's own value wins.
- Exporters share one property set or material between many elements, so each is read once.
- 20,000 generated walls with 10 properties each (18 MB) read in about 0.56 s natively. Chrome
  was not measured. IFC-07 measures opening a file and decides on a worker (IFC-09).

## Steps

1. **Types (IFC-03).** A table from IFC class to `props::types`, six new kinds with glyphs, and
   spaces marked to start hidden. Test: every row, and the sample house.
2. **Properties and materials (IFC-05).** `crates/basil-ifc/src/properties.rs`. Single, list,
   enumerated and bounded values with units; materials by layer, list, profile and constituent.
   Test: the sample house, one small file per kind, and the robustness fuzz tests.
3. **Nothing dropped silently.** Whatever isn't read is counted in `skipped`. Test: missing
   records, unsupported kinds, unreadable units, and sets or materials that disagree.

## Risks and open questions

- **Not read, but counted:** nested (`IfcComplexProperty`), table and reference properties, and
  the older predefined sets such as `IfcDoorLiningProperties`. Real exports (USR-02) will show
  whether they matter.
- **Layer thickness is not kept,** only the materials' names.

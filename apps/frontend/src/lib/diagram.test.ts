import { describe, expect, it } from 'vitest';
import { drawioXml, levels, type DiagramSpec } from './diagram';

const spec: DiagramSpec = {
  direction: 'TD',
  nodes: [
    { id: 'A', label: 'Order placed', shape: 'terminal' },
    { id: 'B', label: 'Payment ok?', shape: 'decision' },
    { id: 'C', label: 'Ship <it>', shape: 'process' },
    { id: 'D', label: 'Cancel', shape: 'process' },
  ],
  edges: [
    { from: 'A', to: 'B' },
    { from: 'B', to: 'C', label: 'yes' },
    { from: 'B', to: 'D', label: 'no' },
    { from: 'D', to: 'A' },
  ],
};

describe('diagram', () => {
  it('puts every node one level below its predecessor and ignores loops', () => {
    const l = levels(spec);
    expect([l.get('A'), l.get('B'), l.get('C'), l.get('D')]).toEqual([
      0, 1, 2, 2,
    ]);
  });

  it('writes every node and link as a draw.io cell, with escaped labels', () => {
    const xml = drawioXml(spec);
    expect(xml.startsWith('<mxGraphModel')).toBe(true);
    expect(xml.match(/vertex="1"/g)).toHaveLength(4);
    expect(xml.match(/edge="1"/g)).toHaveLength(4);
    expect(xml).toContain('Ship &lt;it&gt;');
    expect(xml).toContain('source="n-A" target="n-B"');
    expect(
      new DOMParser()
        .parseFromString(xml, 'text/xml')
        .querySelector('parsererror'),
    ).toBeNull();
  });

  it('lays a left-to-right diagram out across', () => {
    const xml = drawioXml({ ...spec, direction: 'LR' });
    const xs = [...xml.matchAll(/x="(\d+)"/g)].map((m) => Number(m[1]));
    expect(Math.max(...xs)).toBeGreaterThan(300);
  });

  it('draws an AWS service with its icon', () => {
    const xml = drawioXml({
      direction: 'LR',
      nodes: [
        { id: 'A', label: 'Users', shape: 'terminal' },
        { id: 'B', label: 'Lambda', shape: 'aws:lambda:ED7100' },
      ],
      edges: [{ from: 'A', to: 'B' }],
    });
    expect(xml).toContain('shape=mxgraph.aws4.resourceIcon');
    expect(xml).toContain('resIcon=mxgraph.aws4.lambda;');
    expect(xml).toContain('fillColor=#ED7100');
  });

  it('frames the services as the AWS cloud, with the people outside', () => {
    const xml = drawioXml({
      direction: 'LR',
      nodes: [
        { id: 'A', label: 'Users', shape: 'aws:users:232F3E' },
        { id: 'B', label: 'CloudFront', shape: 'aws:cloudfront:8C4FFF' },
        { id: 'C', label: 'S3', shape: 'aws:s3:7AA116' },
      ],
      edges: [
        { from: 'A', to: 'B' },
        { from: 'B', to: 'C' },
      ],
    });
    expect(xml).toContain('value="AWS Cloud"');
    expect(xml).toContain('shape=mxgraph.aws4.users;');
    expect(xml.indexOf('id="cloud"')).toBeLessThan(xml.indexOf('id="n-A"'));
  });
});

// Os arquivos .dxbc saem deste texto, pela D3DCompile da d3dcompiler_47.dll do Wine 10,
// com as entradas `vs` (vs_5_0) e `ps` (ps_5_0). Os .dxil, o formato dos jogos atuais, saem do
// DXC 1.10: dxc -T vs_6_0 -E vs -Qstrip_debug -Qstrip_reflect -Fo triangulo.vs.dxil (e `ps`).
struct V {
    float4 p : SV_Position;
    float3 c : COLOR;
};

V vs(uint i : SV_VertexID) {
    float2 q[3] = {float2(0, 0.8), float2(0.8, -0.8), float2(-0.8, -0.8)};
    float3 k[3] = {float3(1, 0, 0), float3(0, 1, 0), float3(0, 0, 1)};
    V v;
    v.p = float4(q[i], 0, 1);
    v.c = k[i];
    return v;
}

float4 ps(V v) : SV_Target {
    return float4(v.c, 1);
}

#version 450
// Triângulo sem buffer de vértices, girado pelo ângulo recebido.
layout(push_constant) uniform Giro { float angulo; float proporcao; } giro;
layout(location = 0) out vec3 cor;

const vec2 PONTOS[3] = vec2[](vec2(0.0, -0.8), vec2(0.6928, 0.4), vec2(-0.6928, 0.4));
const vec3 CORES[3] = vec3[](vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0), vec3(0.0, 0.0, 1.0));

void main() {
    vec2 p = PONTOS[gl_VertexIndex];
    float s = sin(giro.angulo), c = cos(giro.angulo);
    gl_Position = vec4((c * p.x - s * p.y) * giro.proporcao, s * p.x + c * p.y, 0.0, 1.0);
    cor = CORES[gl_VertexIndex];
}

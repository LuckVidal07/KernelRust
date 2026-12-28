#version 450
layout(location = 0) in vec3 cor;
layout(location = 0) out vec4 saida;

void main() {
    saida = vec4(cor, 1.0);
}

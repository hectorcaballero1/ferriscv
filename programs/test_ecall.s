# shifts — demo de ecall con input. Lee un entero n y muestra n, n*2, n*4 y n*8,
# calculando los productos con desplazamientos de bits (slli):
#   n*2 = n<<1,  n*4 = n<<2,  n*8 = n<<3.  (multiplicar por 2^k es un shift de k)
#
# Salida esperada para n = 5:
#   Ingresa un entero: 5
#   n     = 5
#   n * 2 = 10
#   n * 4 = 20
#   n * 8 = 40
#
# Usa input (ecall 5): demuestralo en el REPL o con el popup de la TUI.
# Servicios (a7): 4 print_string, 5 read_int, 1 print_int, 11 print_char, 10 exit.

.data
prompt: .asciz "Ingresa un entero: "
l_n:    .asciz "n     = "
l_2:    .asciz "n * 2 = "
l_4:    .asciz "n * 4 = "
l_8:    .asciz "n * 8 = "

.text
.globl _start
_start:
        la   a0, prompt        # "Ingresa un entero: "
        li   a7, 4
        ecall

        li   a7, 5             # lee un entero -> a0
        ecall
        mv   s0, a0            # s0 = n

        la   a0, l_n           # "n     = "
        li   a7, 4
        ecall
        mv   a0, s0            # imprime n
        li   a7, 1
        ecall
        li   a0, 10            # '\n'
        li   a7, 11
        ecall

        la   a0, l_2           # "n * 2 = "
        li   a7, 4
        ecall
        slli a0, s0, 1         # n << 1 = n*2
        li   a7, 1
        ecall
        li   a0, 10
        li   a7, 11
        ecall

        la   a0, l_4           # "n * 4 = "
        li   a7, 4
        ecall
        slli a0, s0, 2         # n << 2 = n*4
        li   a7, 1
        ecall
        li   a0, 10
        li   a7, 11
        ecall

        la   a0, l_8           # "n * 8 = "
        li   a7, 4
        ecall
        slli a0, s0, 3         # n << 3 = n*8
        li   a7, 1
        ecall
        li   a0, 10
        li   a7, 11
        ecall

        li   a7, 10            # exit
        ecall

// A typedef nothing uses is reported, whatever type it names; one a
// declaration, a port, a parameter, a cast, `$bits`, `type()` or another
// typedef names is used, and so is an enum with a member that is read.
package p;
  typedef logic [7:0] byte_t;
endpackage

module m #(
  parameter type T = logic
) (
  input  p::byte_t   a,
  output logic [3:0] y
);
  typedef logic [3:0] word_t;
  typedef logic [3:0] spare_t;
  typedef enum logic [1:0] {Idle, Busy} state_e;
  typedef enum logic [1:0] {Red, Green} color_e;
  typedef enum logic {Fast, Slow} speed_e;
  typedef struct packed { logic x; logic y; } pair_t;
  typedef union packed { logic [1:0] b; pair_t p; } either_t;
  typedef struct packed { logic x; } lone_t;
  typedef logic [1:0] cast_t;
  typedef logic [1:0] sized_t;
  typedef logic [1:0] queried_t;
  typedef logic [1:0] param_t;
  typedef logic [1:0] chained_t;
  typedef chained_t outer_t;

  word_t w;
  state_e state;
  either_t e;
  logic [$bits(sized_t)-1:0] n;
  logic [$bits(type(queried_t))-1:0] q;
  m2 #(.T(param_t)) u ();
  logic speed;
  initial begin
    speed = Fast;
    state = Idle;
    y = 4'(cast_t'(a));
    q = '0;
  end

  function automatic void f();
    typedef logic [1:0] local_t;
    typedef logic [1:0] spare_local_t;
    local_t l;
    l = '0;
  endfunction
  initial f();

  outer_t o;
endmodule

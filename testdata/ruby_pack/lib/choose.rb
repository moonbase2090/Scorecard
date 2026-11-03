# frozen_string_literal: true

def choose(n)
  if n > 0
    "pos"
  else
    "neg"
  end
end

def unused(n)
  return 0 if n.nil?

  n * 2
end
